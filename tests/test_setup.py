"""Local setup and recovery. No network, driver, prefix or real title."""
from pathlib import Path
import hashlib
import io
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch
from dataclasses import replace

sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from astral import core, engines, jobs, proton, preflight, payload


class Setup(unittest.TestCase):
    def setUp(self):
        tmp=tempfile.TemporaryDirectory(prefix="ASTRAL setup ")
        self.addCleanup(tmp.cleanup)
        self.root=Path(tmp.name)
        self.paths=core.Paths(*(self.root/k for k in ("cfg","data","cache","state"))).init()
        self.cfg=core.DEFAULTS|dict(runner="proton",trainer=True,game="")

    def test_no_game_or_mod_for_runtime_check(self):
        with patch.object(engines,"runner_problem",return_value=""):
            with self.assertRaisesRegex(core.Problem,"Set up compiler"),engines.plan(self.paths,self.cfg,"runtime"):
                self.fail()
        with patch.object(payload,"vodka",return_value=self.root), self.paths.exclusive() as fd, \
             patch.object(engines,"compiler_ready",return_value=True),patch.object(engines,"runner_problem",return_value=""):
            with engines.plan(self.paths,self.cfg,"runtime") as j:
                self.assertEqual(j.argv,["/bin/bash","linux/run.sh","--config"])
                self.assertNotIn("LARP_MODS_DIR",j.env)
                self.assertEqual(j.env["LARP_NO_MODS"],"1")
                self.assertEqual(j.env["LARP_LINUX_DATA"],str(self.paths.shared))
            self.assertFalse(self.paths.shared.exists())
            probe=jobs.Task(self.paths,self.cfg,fd)
            with patch.object(probe,"execute",return_value=0),self.assertRaises(core.Problem):
                probe.run("runtime")   # a zero exit by itself does not count
            probe.lines.extend(["data_dir    : Z:"+str(self.paths.shared).replace("/","\\"),
                                "cache_dir   : Z:"+str(self.paths.cache/"vodka").replace("/","\\")])
            with patch.object(probe,"execute",return_value=0):
                self.assertIn("VODKA started",probe.run("runtime"))
        with self.assertRaises(core.Problem),engines.plan(self.paths,self.cfg|dict(engine="pengvin"),"runtime"):
            self.fail()
        with self.assertRaises(core.Problem),engines.plan(self.paths,self.cfg|dict(runner="wine"),"runtime"):
            self.fail()

    def test_mesa_requires_local_manifest_and_revision(self):
        p=self.paths
        stamp=p.deps/"mesa-inst/.pengvin.json"
        local=p.deps/"mesa-inst/lib/libvulkan_radeon.so"
        self.assertFalse(preflight.radv_ready(p))
        core.atomic(local,b"fixture")
        core.write_json(p.radv,dict(ICD=dict(library_path=str(local))))
        self.assertFalse(preflight.radv_ready(p))
        core.write_json(stamp,dict(pin=preflight.PIN))
        self.assertTrue(preflight.radv_ready(p))
        core.write_json(stamp,dict(pin="old"))
        self.assertFalse(preflight.radv_ready(p))
        core.write_json(stamp,dict(pin=preflight.PIN))
        core.write_json(p.radv,dict(ICD=dict(library_path="/old/location/libvulkan_radeon.so")))
        self.assertFalse(preflight.radv_ready(p))
        core.atomic(p.radv,b"invalid")
        self.assertFalse(preflight.radv_ready(p))
        self.assertIn(preflight.UBUNTU,(core.ROOT/"FIRST-STEPS.md").read_text())

    def archive(self,base="umu",binary="umu-run",link="umu-run"):
        buf=io.BytesIO()
        with tarfile.open(fileobj=buf,mode="w") as tar:
            f=tarfile.TarInfo(base+"/"+binary)
            data=b"fixture only"
            f.mode=0o755
            f.size=len(data)
            tar.addfile(f,io.BytesIO(data))
            if link:
                l=tarfile.TarInfo(base+"/alias")
                l.type=tarfile.SYMTYPE
                l.linkname=link
                tar.addfile(l)
        output=self.root/(base+".tar")
        output.write_bytes(buf.getvalue())
        return output,proton.Archive(base,"qa:"+base,core.digest(output),output.stat().st_size,2 if link else 1,len(data))

    def test_runner_extract(self):
        f,spec=self.archive()
        dest=core.private(self.root/"extracted")
        proton._extract(f,spec,dest)
        self.assertEqual((dest/"umu/alias").read_bytes(),b"fixture only")
        self.assertTrue((dest/"umu/umu-run").stat().st_mode&0o100)
        for other in [replace(spec,sha256="0"*64),replace(spec,count=3),replace(spec,expanded=5)]:
            with self.assertRaises(core.Problem),tempfile.TemporaryDirectory(dir=self.root) as sub:
                proton._extract(f,other,Path(sub))
        for link in ["../outside","/absolute","missing"]:
            f,spec=self.archive(link=link)
            with self.assertRaises((core.Problem,OSError)),tempfile.TemporaryDirectory(dir=self.root) as sub:
                proton._extract(f,spec,Path(sub))

    def test_setup_interrupted_then_retry(self):
        u,s=self.archive()
        g,t=self.archive(proton.GE,"proton","proton")
        calls=[]
        def get(address,size,out,report):
            calls.append(address)
            if len(calls)==2:
                raise OSError("offline")
            return out.write((u if address==s.address else g).read_bytes())
        check=hashlib.sha256(b"fixture only").hexdigest()
        with patch.multiple(proton,PACKS=(s,t),UMU_SHA=check,PROTON_SHA=check),\
             patch.object(proton,"space"),patch.object(subprocess,"run",return_value=subprocess.CompletedProcess([],0,proton.UMU,"")):
            with self.assertRaises(OSError):
                proton.setup(self.paths,lambda _:None,get)
            self.assertFalse(proton.ready(self.paths))
            self.assertEqual(list(proton.location(self.paths).parent.iterdir()),[])
            proton.setup(self.paths,lambda _:None,get)
            self.assertTrue(proton.ready(self.paths))
            self.assertEqual(len(calls),4)
            proton.setup(self.paths,lambda _:None,get)
            self.assertEqual(len(calls),4)
            cfg=core.DEFAULTS|dict(runner="managed")
            env=engines.vodka_env(self.paths,cfg,self.root,None)
            self.assertEqual(Path(env["PROTONPATH"]),proton.location(self.paths)/proton.GE)
            self.assertEqual(Path(env["PATH"].split(":")[0]),proton.location(self.paths)/"umu")
            core.atomic(proton.location(self.paths)/"umu/umu-run",b"modified",0o700)
            self.assertFalse(proton.ready(self.paths))
            with self.assertRaises(core.Problem):
                engines.vodka_env(self.paths,cfg,self.root,None)

if __name__=="__main__":
    unittest.main()
