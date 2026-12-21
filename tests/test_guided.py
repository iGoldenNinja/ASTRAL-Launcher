"""Regression tests for optional Linux runtime setup. No game or external network."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import Mock,patch

sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from astral import core,engines,hardware,jobs,payload,preflight,proton

GPU = hardware.GPU("AMD Radeon RX 9070 XT (RADV GFX1201)",0x1002,0x7550,"1.4.318",True)
READY = hardware.Machine("Test CPU",True,16,32,(GPU,))
NONE = hardware.Machine("Test CPU",True,16,32,())


class Guided(unittest.TestCase):
    def setUp(self):
        tmp=tempfile.TemporaryDirectory(prefix="ASTRAL Guest ")
        self.addCleanup(tmp.cleanup)
        self.folder=Path(tmp.name)
        self.p=core.Paths(*(self.folder/n for n in ("config","data root","cache","state"))).init()
        self.game=core.private(self.folder/"game")
        for n in (core.GAME_EXE,"appdata0.rpf","shaders.rpf",*core.PG_LIBS):
            (self.game/n).write_bytes(b"Inert test fixture")
        self.cfg=core.DEFAULTS|dict(game=str(self.game))
        self.native=self.cfg|dict(engine="pengvin")

    def test_reported_device(self):
        output="""GPU0:
  deviceName = AMD Radeon RX 9070 XT (RADV GFX1201)
  deviceID = 0x7550
  vendorID = 0x1002
  apiVersion = 1.4.318
  deviceType = PHYSICAL_DEVICE_TYPE_DISCRETE_GPU
GPU1:
  deviceName = llvmpipe (LLVM)
  deviceType = PHYSICAL_DEVICE_TYPE_CPU
  vendorID = 0x10005
  deviceID = 0x0000
  apiVersion = 1.4.318"""
        self.assertEqual(hardware.parse_adapters(output),(GPU,))
        self.assertEqual(READY.allowed("pengvin").generation,4)
        self.assertEqual(READY.allowed("vodka").pci,"1002:7550")

    def test_native_without_build_tools(self):
        self.assertFalse(preflight.radv_ready(self.p))
        self.assertFalse(preflight.use_local(self.p))
        self.assertEqual(engines.next_step(self.p,self.native,READY)[0],"play")
        with patch.object(hardware,"probe",return_value=READY) as probe,patch.object(preflight,"check_library"),\
             patch.object(preflight,"missing",side_effect=AssertionError("Build tools not needed")):
            with engines.plan(self.p,self.native,"check") as job:
                self.assertIn("--dry-run",job.argv)
                self.assertIn("driver.gpu=1002:7550",job.argv)
                self.assertTrue(any(a.startswith("driver.vulkan={") and "radeon_icd.x86_64.json" in a for a in job.argv))
                self.assertNotIn("setup",job.argv)
                self.assertNotIn("VK_DRIVER_FILES",job.env)
            self.assertEqual(probe.call_args.args,(core.ROOT/preflight.MANIFEST,))
        self.assertFalse(self.p.radv.exists())

    def test_private_probe_does_not_change_parent(self):
        with patch.dict(os.environ,{"VK_ICD_FILENAMES":"old","VK_DRIVER_FILES":"system","DISPLAY":":10"}),\
             patch.object(subprocess,"run",return_value=SimpleNamespace(stdout=b"")) as sub, \
             patch.object(hardware.shutil,"which",return_value="/usr/bin/vulkaninfo"):
            manifest=preflight.driver_manifest(self.p)
            hardware.probe(manifest)
            env=sub.call_args.kwargs["env"]
            self.assertEqual(env["VK_DRIVER_FILES"],str(manifest))
            self.assertEqual(env["AMDGPU_ASIC_ID_TABLE_PATHS"],str(manifest.parent))
            self.assertNotIn("VK_ICD_FILENAMES",env)
            self.assertNotIn("DISPLAY",env)
            self.assertEqual(os.environ["VK_DRIVER_FILES"],"system")

    def test_missing_private_gpu_stops_before_engine(self):
        with patch.object(hardware,"probe",side_effect=[READY,NONE]),patch.object(preflight,"check_library"),\
             patch.object(engines,"pengvin_job") as runner,self.assertRaisesRegex(core.Problem,"1002:7550"):
            with engines.plan(self.p,self.native,"check"):
                self.fail()
        runner.assert_not_called()

    def test_missing_desktop_lib(self):
        result=SimpleNamespace(returncode=1,stderr=b"OSError: libxcb-sync.so.1: cannot open shared object file")
        with patch.object(subprocess,"run",return_value=result),self.assertRaisesRegex(core.Problem,"libxcb-sync1"):
            preflight.check_library()

    def test_local_build_survives_and_selection_is_reversible(self):
        core.save(self.p,self.native)
        old=core.read_bytes(self.p.prefs)
        place=self.p.deps/"mesa-inst"
        path=place/"lib/libvulkan_radeon.so"
        core.atomic(path,b"local fixture")
        core.write_json(place/".pengvin.json",{"pin":preflight.PIN})
        core.write_json(self.p.radv,{"ICD":{"library_path":str(path)}})
        self.assertEqual(preflight.driver_manifest(self.p),self.p.radv)
        with patch.object(hardware,"probe",return_value=READY),engines.plan(self.p,self.native,"check") as job:
            self.assertIn("driver.vulkan=radv",job.argv)
        preflight.choose_local(self.p,False)
        self.assertEqual(preflight.driver_manifest(self.p),core.ROOT/preflight.MANIFEST)
        preflight.choose_local(self.p,True)
        self.assertEqual(preflight.driver_manifest(self.p),self.p.radv)
        core.write_json(place/".pengvin.json",{"pin":"old"})
        self.assertEqual(preflight.driver_manifest(self.p),core.ROOT/preflight.MANIFEST)
        self.assertEqual(core.read_bytes(path),b"local fixture")
        self.assertEqual(core.read_bytes(self.p.prefs),old)

    def test_wrong_bundle(self):
        for name in [preflight.DRIVER,preflight.MANIFEST,"payload/radv/amdgpu.ids"]:
            with patch.dict(payload.PINS,{name:'0'*64}),self.assertRaisesRegex(core.Problem,"Reinstall"):
                preflight.driver_manifest(self.p)

    def test_volume_flags_inform_but_do_not_change_game(self):
        with patch.object(preflight.os,"statvfs",return_value=SimpleNamespace(f_flag=os.ST_NOEXEC|os.ST_RDONLY)):
            self.assertIn("read-only and noexec",preflight.game_notice(self.game))
            self.assertIn("read-only",preflight.data_issue(self.p))
        with patch.object(preflight.os,"statvfs",return_value=SimpleNamespace(f_flag=os.ST_NOEXEC)):
            self.assertIn("noexec",preflight.data_issue(self.p))
        with patch.object(preflight.os,"statvfs",return_value=SimpleNamespace(f_flag=0)):
            self.assertFalse(preflight.game_notice(self.game))

    def test_build_list_only_when_requested(self):
        # Exercise a desktop with a compiler installed and no optional build dependencies.
        report=subprocess.CompletedProcess([],1,"gcc installed\ng++ installed\nmake installed\npkg-config installed\n")
        with patch.object(preflight.shutil,"which",return_value="/usr/bin/dpkg-query"),\
             patch.object(subprocess,"run",return_value=report) as call:
            names=preflight.build_packages()
        self.assertEqual(len(names),25)
        self.assertIn("libxcb-keysyms1-dev",names)
        self.assertIn("python3-venv",names)
        self.assertEqual(call.call_args.args[0][0],"/usr/bin/dpkg-query")
        self.assertNotIn("sudo",call.call_args.args[0])

    def test_setup_plan_does_not_override_external_runners(self):
        self.assertEqual(engines.managed_steps(self.p,self.cfg),("proton","compiler"))
        self.assertEqual(engines.next_step(self.p,self.cfg,READY)[0],"managed")
        for cfg in [self.native,self.cfg|dict(runner="proton"),self.cfg|dict(runner="wine")]:
            self.assertFalse(engines.managed_steps(self.p,cfg))
            with self.assertRaises(core.Problem):
                jobs.Task(self.p,cfg,0).setup_vodka(("compiler",))

    def test_no_extra_unapproved_step(self):
        with patch.object(proton,"setup") as setup:
            for allowed in [(),("compiler",),("proton",),("other",)]:
                with self.assertRaises(core.Problem):jobs.Task(self.p,self.cfg,0).setup_vodka(allowed)
            setup.assert_not_called()

    def test_only_missing_steps_and_config_test(self):
        for missing in [("compiler",),("proton",),("proton","compiler")]:
            task=jobs.Task(self.p,self.cfg,0)
            with patch.object(engines,"managed_steps",return_value=missing),\
                 patch.object(engines,"setup_problem",return_value=""),\
                 patch.object(proton,"ready",return_value=True),\
                 patch.object(proton,"setup") as setup,patch.object(task,"run") as run:
                self.assertIn("setup passed",task.setup_vodka(("proton","compiler")))
                self.assertEqual(setup.call_count,int("proton" in missing))
                self.assertEqual([v.args[0] for v in run.call_args_list],
                                 (["compiler"] if "compiler" in missing else [])+["runtime"])

    def test_setup_cancel_and_incomplete_runner(self):
        task=jobs.Task(self.p,self.cfg,0)
        task.cancel.set()
        with patch.object(engines,"setup_problem",return_value=""),patch.object(proton,"setup") as setup,\
             self.assertRaisesRegex(core.Problem,"stopped"):
            task.setup_vodka(("proton","compiler"))
        setup.assert_not_called()
        core.private(proton.location(self.p))
        self.assertIn("incomplete",engines.setup_problem(self.p,self.cfg,("proton",)))

    def test_local_summary_omits_paths_and_preserves_files(self):
        before=core.inventory(self.folder)
        with patch.object(hardware,"probe",return_value=READY),patch.object(preflight,"check_library"),\
             patch.object(preflight,"missing",side_effect=AssertionError("No builds")),\
             patch.object(engines,"setup_problem",return_value=""):
            report=engines.setup_report(self.p,self.cfg,READY)
        self.assertIn("Set up VODKA",report)
        self.assertIn("1002:7550",report)
        self.assertIn("Bundled RADV",report)
        self.assertNotIn(str(self.folder),report)
        self.assertEqual(core.inventory(self.folder),before)


if __name__=="__main__":
    unittest.main()
