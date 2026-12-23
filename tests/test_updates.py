"""Exercise the real Ed25519 verification and commit with disposable keys and no remote writes."""
from pathlib import Path
import base64
import hashlib
import io
import json
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch
sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from astral import channel as c, install, core, VODKA, PENGVIN, REVISION


def future(delta):
    major,minor,patch_number=c.version(c.VERSION)
    return f"{major}.{minor}.{patch_number+delta}"


def kg(root):
    key, pub=root/"private.pem",root/"release.pub"
    subprocess.run(["/usr/bin/openssl","genpkey","-algorithm","ed25519","-out",key],check=True)
    subprocess.run(["/usr/bin/openssl","pkey","-in",key,"-pubout","-out",pub],check=True)
    return key,pub


def signed(root,key,m):
    content=json.dumps(m,sort_keys=True,separators=(",",":")).encode()
    (root/"record").write_bytes(content)
    sig=subprocess.check_output(["/usr/bin/openssl","pkeyutl","-sign","-rawin","-inkey",key,"-in",root/"record"])
    return json.dumps({n:base64.b64encode(b).decode() for n,b in (("signed",content),("signature",sig))}).encode()


def metadata(m):
    return {"tag_name":"linux-v"+m["version"],"draft":False,"prerelease":True,"assets":[dict(
        name=c.name(m["version"]),digest="sha256:"+m["sha256"],state="uploaded",
        browser_download_url=c.url(m["version"]),size=m["size"])]}


class TestUpdates(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root=Path(self.temp.name)
        self.paths=core.Paths(*(self.root/p for p in ["config","data","cache","state"])).init()
        self.key,self.pub=kg(self.root)
        for field,value in (("PUB",self.pub),("KEY_HASH",core.digest(self.pub))):
            worker=patch.object(c,field,value)
            worker.start()
            self.addCleanup(worker.stop)
        self.fixture()

    def fixture(self,v=future(1),broken=False):
        files={n:b"test" for n in install.FILES}
        files["launch.py"]=("raise SystemExit(1)" if broken else f"print('ASTRAL Linux {v} OK')").encode()
        files["astral/release.pub"]=self.pub.read_bytes()
        buf=io.BytesIO()
        with tarfile.open(fileobj=buf,mode="w:gz") as tar:
            for k,b in files.items():
                member=tarfile.TarInfo("ASTRAL/"+k)
                member.size=len(b)
                tar.addfile(member,io.BytesIO(b))
        self.bundle=buf.getvalue()
        hashes={k:hashlib.sha256(data).hexdigest() for k,data in files.items()}
        self.m=dict(format=1,channel=c.CHANNEL,version=v,vodka=VODKA,pengvin=PENGVIN,pengvin_revision=REVISION,
                    sha256=hashlib.sha256(self.bundle).hexdigest(),size=len(self.bundle),
                    tree=install.tree_id(hashes),notes=["Offline fixture"])
        self.notice=signed(self.root,self.key,self.m)
        self.github=metadata(self.m)
        self.requests=[]

    def get(self,url,limit=core.MIB,out=None,report=None):
        self.requests.append(url)
        if url==c.FEED:
            return self.notice
        if url==c.UPSTREAM:
            return json.dumps(dict(tag_name="v"+VODKA,html_url=c.VODKA_PAGE+"/releases/tag/v"+VODKA,draft=False,prerelease=False,assets=[])).encode()
        if url.endswith("/remotes/"+c.DELEGATE):
            return json.dumps(dict(id=c.DELEGATE,heads={"main":REVISION},refs={"refs/heads/main":REVISION},delegate=True)).encode()
        if url==c.API+c.PROJECT+"/releases/tags/linux-v"+self.m["version"]:
            return json.dumps(self.github).encode()
        if url==c.site_url(self.m["version"]) and out:
            return out.write(self.bundle)
        raise AssertionError(url)

    def stage(self):
        return install.stage(self.paths,self.notice,get=self.get)

    def test_no_download_until_accept(self):
        status,envelope=c.scan(self.get)
        self.assertEqual(envelope,self.notice)
        self.assertTrue(status["pengvin"].startswith("Up to date"))
        self.assertTrue(status["vodka"].startswith("Up to date"))
        self.assertEqual(len(self.requests),5)
        self.assertFalse(any(r.endswith(".tar.gz") for r in self.requests))
        self.assertFalse((self.paths.data/"active.json").exists())

    def test_round_trip(self):
        core.save(self.paths,core.DEFAULTS|{"trainer":True,"hint_seen":True})
        core.atomic(self.paths.shared/"progress",b"demo")
        core.atomic(self.paths.cache/"pipeline",b"retained")
        a=self.stage()
        self.assertEqual(install.selected(self.paths),install.entry(self.paths,a))
        self.fixture(future(2))
        b=self.stage()
        self.assertEqual(install.pointers(self.paths),{"current":b,"previous":a})
        self.assertEqual(install.undo(self.paths),a)
        self.assertEqual(install.selected(self.paths),install.entry(self.paths,a))
        self.assertEqual(self.stage(),b)
        self.assertEqual((self.paths.shared/"progress").read_bytes(),b"demo")
        self.assertEqual((self.paths.cache/"pipeline").read_bytes(),b"retained")
        self.assertTrue(core.load(self.paths)["hint_seen"])
        self.assertTrue(core.load(self.paths)["trainer"])
        with self.assertRaises(core.Problem):
            self.stage()

    def test_shortcut_tracks_original_after_rollback(self):
        original = self.root / "Installed Launcher"
        with patch.object(install,"ROOT",original):
            shortcut = install.desktop(self.paths)
        before = shortcut.read_bytes()
        self.assertIn(str(original / "ASTRAL.sh"),before.decode())
        ver = self.stage()
        with patch.object(install,"ROOT",install.entry(self.paths,ver)):
            self.assertTrue(install.managed_copy(self.paths))
            with self.assertRaisesRegex(core.Problem,"original launcher shortcut"):
                install.desktop(self.paths)
        self.assertIsNone(install.undo(self.paths))
        self.assertEqual(shortcut.read_bytes(),before)

    def test_original_fallback(self):
        self.stage()
        self.assertIsNone(install.undo(self.paths))
        self.assertIsNone(install.selected(self.paths))

    def test_decline_wrong_platform_and_version(self):
        for key,next_ in [("version",c.VERSION),("version","1.2.1"),("version","1.1.2"),("version","../2"),("channel","win64"),
                          ("size",True),("size",2**33),("notes",["invalid\n"]),("tree",""),("url","https://example.org/")]:
            self.notice=signed(self.root,self.key,self.m|{key:next_})
            with self.assertRaises(core.Problem):
                self.stage()
        self.assertFalse(self.requests)

    def test_unsigned_or_changed_notices(self):
        outer=json.loads(self.notice)
        outer["signed"]=base64.b64encode(b'{"no":"sig"}').decode()
        for notice in [b"{}",b"null",b"<!DOCTYPE html>",b"broken",self.notice[:40],json.dumps(outer).encode()]:
            with self.assertRaises(core.Problem):
                c.decode(notice)

    def test_mismatch(self):
        self.github["assets"][0]["digest"]="sha256:"+"a"*64
        with self.assertRaises(core.Problem):
            self.stage()
        self.github=metadata(self.m)
        self.github["assets"].append({"name":"AsTrAl-Win64.Zip"})
        with self.assertRaises(core.Problem):
            self.stage()
        self.github=metadata(self.m)
        self.bundle=self.bundle[:-3]
        with self.assertRaises(core.Problem):
            self.stage()
        self.assertIsNone(install.selected(self.paths))

    def test_partial_download_and_crash_before_commit(self):
        self.stage()
        before=install.selected(self.paths)
        self.fixture(future(2))
        def partial(url,limit=core.MIB,out=None,report=None):
            if out:
                out.write(b"truncated")
                raise OSError("simulated network interruption")
            return self.get(url)
        with self.assertRaises(OSError):
            install.stage(self.paths,self.notice,get=partial)
        self.assertEqual(install.selected(self.paths),before)
        with patch.object(install,"write_json",side_effect=OSError("before commit")),self.assertRaises(OSError):
            self.stage()
        self.assertEqual(install.selected(self.paths),before)
        self.assertEqual(self.stage(),future(2))

    def test_smoke_failure(self):
        self.fixture(broken=True)
        with self.assertRaisesRegex(core.Problem,"self-test"):
            self.stage()
        self.assertIsNone(install.selected(self.paths))

    def test_tree_changed_after_install(self):
        ver=self.stage()
        (install.entry(self.paths,ver)/"launch.py").write_text("replaced")
        with self.assertRaises(core.Problem):
            install.selected(self.paths)

    def test_no_unsafe_paths(self):
        for name in ["ASTRAL/../example","ASTRAL//tmp/example","ASTRAL/.hidden","ASTRAL/astral/../file","ASTRAL/astral/B.py"]:
            stream=io.BytesIO()
            with tarfile.open(fileobj=stream,mode="w:gz") as tar:
                item=tarfile.TarInfo(name)
                if name.endswith("B.py"):
                    item.type=tarfile.SYMTYPE
                    item.linkname="/tmp/example"
                tar.addfile(item)
            pack=self.root/"unsafe"
            pack.write_bytes(stream.getvalue())
            with self.assertRaises(core.Problem):
                install.unpack(pack,self.root/"unpacked")
        self.assertFalse((self.root/"example").exists())

    def test_url_policy(self):
        for u in ("http://github.com/r", "https://github.com.evil.invalid/a","https://localhost/x",
                  "https://github.com:8443/", "https://test@github.com/a", "file:///tmp/foo"):
            with self.assertRaises(core.Problem):
                c.verify_url(u)
        with self.assertRaises(core.Problem):
            c.Redirects().redirect_request(c.urllib.request.Request(c.FEED),None,302,"",{},c.UPSTREAM)

    def test_node_disagreement(self):
        def disagree(url):
            data=self.get(url)
            if c.NODES[1] in url:
                return data.replace(REVISION.encode(),b"1"*40)
            return data
        with self.assertRaisesRegex(core.Problem,"disagree"):
            c.pengvin(disagree)
        self.assertIsNone(install.selected(self.paths))

    def test_site_unlisted(self):
        text,n=c.official(lambda *args:b"<!doctype html>")
        self.assertIn("No Linux feed",text)
        self.assertIsNone(n)


if __name__=="__main__":
    unittest.main()
