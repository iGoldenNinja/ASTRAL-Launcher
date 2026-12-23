"""Supported releases only. Test archives contain inert data and are never loaded."""
from dataclasses import replace
import hashlib
import io
import json
import os
from pathlib import Path
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from astral import catalog as c, core, mod_updates as updates, mods


def stamp(data):
    return hashlib.sha256(data).hexdigest()


def weather(version, abi="1.2", additional=None):
    mem = io.BytesIO()
    # No native code. Only the initial file identification bytes are needed.
    identification = b"\x7fELF\x02\x01"+bytes(10)+b"\x03\x00\x3e\x00"+bytes(44)
    package = {"librandom_weather.so": identification,
               "mod.toml": (f'name="Random Weather"\nversion="{version}"\nabi="{abi}"\n'
                            'library="librandom_weather.so"\n').encode()}
    if additional:
        package[additional] = b"unexpected"
    with tarfile.open(fileobj=mem, mode="w:gz") as archive:
        for name, payload in package.items():
            info = tarfile.TarInfo("random-weather/"+name)
            info.size = len(payload)
            archive.addfile(info, io.BytesIO(payload))
    return mem.getvalue()


def metadata(version, data):
    name = f"random-weather-{version}.tar.gz"
    return dict(tag_name="v"+version, html_url=c.WEATHER+"/releases/tag/v"+version, draft=False,
                prerelease=False, assets=[dict(name=name, size=len(data), state="uploaded",
                digest="sha256:"+stamp(data), browser_download_url=f"{c.WEATHER}/releases/download/v{version}/{name}")])


class ModUpdateTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.paths = core.Paths(*(Path(tmp.name)/p for p in ("cfg","data","cache","state"))).init()
        self.pair = ("pengvin", "random-weather")
        self.old = b"previous archive fixture"
        item = replace(c.offer(*self.pair), version="1.4.1", sha=stamp(self.old), size=len(self.old))
        override = patch.dict(c.OFFERS, {self.pair:item})
        override.start()
        self.addCleanup(override.stop)
        self.calls = []
        self.data = weather("1.4.2")
        self.meta = metadata("1.4.2", self.data)

    def get(self, url, cap, out=None, report=None):
        self.calls.append(url)
        if out is None:
            self.assertEqual(url, updates.WEATHER_LATEST)
            return json.dumps(self.meta).encode()
        self.assertEqual(url,self.meta["assets"][0]["browser_download_url"])
        self.assertEqual(cap,self.meta["assets"][0]["size"])
        half = len(self.data)//2
        out.write(self.data[:half])
        out.write(self.data[half:])
        return len(self.data)

    def install_fixture(self):
        self.previous = c.package(self.paths,*self.pair)
        self.previous.write_bytes(self.old)
        c.choice(self.paths,*self.pair).write_text(stamp(self.old))
        self.check = c.scan(self.paths,self.get)[self.pair]
        self.assertIsNotNone(self.check.candidate, self.check.error)
        self.assertTrue(c.selected(self.paths,*self.pair))
        self.assertEqual(self.calls,[updates.WEATHER_LATEST])

    def unchanged(self):
        self.assertEqual(c.package(self.paths,*self.pair), self.previous)
        self.assertEqual(self.previous.read_bytes(),self.old)
        self.assertTrue(c.selected(self.paths,*self.pair))
        self.assertFalse(c._receipt(self.paths,*self.pair).exists())

    def test_arbitrary_or_unsupported_mods_are_never_queried(self):
        (self.paths.data/"random-file.so").write_bytes(b"not a catalog asset")
        self.assertEqual(c.scan(self.paths,self.get),{})
        with self.assertRaises(core.Problem):
            c.update(self.paths,"vodka","random-weather",None,get=self.get)
        with self.assertRaises(core.Problem):
            c.update(self.paths,"pengvin","imported",None,get=self.get)
        self.assertFalse(self.calls)

    def test_scan_remember_approve_recheck_and_enable(self):
        self.install_fixture()
        c.remember(self.paths, {self.pair:self.check})
        pending = c.pending(self.paths)
        self.assertEqual(pending, {self.pair:self.check})
        self.assertEqual(len(self.calls),1)
        progress = []
        c.update(self.paths,*self.pair,pending[self.pair],progress.append,self.get)
        self.assertEqual(self.calls,[updates.WEATHER_LATEST]*2+[self.check.candidate.url])
        phases = [p for p in progress if isinstance(p,c.Progress)]
        self.assertEqual(phases[0].fraction,0)
        self.assertTrue(any(0 < tick.fraction < 1 for tick in phases))
        self.assertEqual(phases[-1].fraction,1)
        self.assertIn("Verifying",phases[-1])
        self.assertIn("100%",phases[-1])
        self.assertEqual(self.previous.read_bytes(),self.old)
        self.assertEqual(c.active(self.paths,*self.pair),self.check.candidate)
        self.assertEqual(c.pending(self.paths),{})
        self.assertEqual(c.read_package(self.paths,*self.pair),self.data)
        self.assertFalse(c.selected(self.paths,*self.pair))
        self.assertIsNone(c.scan(self.paths,self.get)[self.pair].candidate)
        with patch.dict(os.environ,{"LARP_NO_MODS":"1"}):
            self.assertRaises(core.Problem,c.enable,self.paths,*self.pair,True)
        with patch.object(mods,"policy"):
            c.enable(self.paths,*self.pair,True)
        self.assertTrue(c.selected(self.paths,*self.pair))
        with self.assertRaises(core.Problem):
            c.update(self.paths,*self.pair,self.check,get=self.get)

    def test_changed_or_missing_approval_never_requests_archive(self):
        self.install_fixture()
        with self.assertRaises(core.Problem):
            c.update(self.paths,*self.pair,None,get=self.get)
        self.meta = metadata("1.4.3",weather("1.4.3"))
        self.assertRaises(core.Problem,c.update,self.paths,*self.pair,self.check,get=self.get)
        self.assertEqual(self.calls,[updates.WEATHER_LATEST]*2)
        self.unchanged()

    def test_partial_oversized_and_wrong_digest_leave_choice_and_archive(self):
        self.install_fixture()
        source = self.data
        for self.data in (source[:-1],source+b"x",source[:-1]+b"y"):
            self.assertRaises(core.Problem,c.update,self.paths,*self.pair,self.check,get=self.get)
            self.unchanged()

    def test_out_of_space_and_interrupted_commit_leave_old_version(self):
        self.install_fixture()
        with patch.object(c,"space",side_effect=core.Problem("Disk full")):
            self.assertRaises(core.Problem,c.update,self.paths,*self.pair,self.check,get=self.get)
        self.assertEqual(self.calls,[updates.WEATHER_LATEST]*2)
        def publish(path,blob):
            if path.name.endswith(".current"):
                raise OSError("Disk full")
            core.atomic(path,blob)
        with patch.object(c,"atomic",side_effect=publish):
            self.assertRaises(OSError,c.update,self.paths,*self.pair,self.check,get=self.get)
        self.unchanged()

    def test_incompatible_new_layout_and_abi(self):
        self.install_fixture()
        for data in (weather("1.4.2","2.0"),weather("1.4.2",additional="other.so"),weather("1.4.3")):
            self.data = data
            self.meta = metadata("1.4.2",data)
            proposed = c.scan(self.paths,self.get)[self.pair]
            self.assertRaises(core.Problem,c.update,self.paths,*self.pair,proposed,get=self.get)
            self.unchanged()

    def test_forged_publisher_metadata_fails_closed(self):
        self.install_fixture()
        row = self.meta["assets"][0]
        changed = [
            {"draft":True},{"prerelease":True},{"html_url":"https://example.org"},
            {"tag_name":"v1.4.2/.."},{ "assets":[row,row]},
            *({"assets":[dict(row,**v)]} for v in (
                {"size":0},{"size":True},{"size":8*core.MIB},{"digest":""},
                {"state":"incomplete"},{"browser_download_url":"https://example.org/file"},
                {"name":"other.tar.gz"}))]
        for wrong in changed:
            bad = self.meta | wrong
            check=c.scan(self.paths,lambda *_:json.dumps(bad).encode())[self.pair]
            self.assertTrue(check.error,wrong)
            self.assertIsNone(check.candidate)
        self.unchanged()

    def test_no_downgrade_or_unversioned_replacement(self):
        self.install_fixture()
        for v in ("1.3.9","1.4.1"):
            self.meta=metadata(v,self.data)
            check=c.scan(self.paths,self.get)[self.pair]
            self.assertTrue(check.error)
            self.assertIsNone(check.candidate)
        self.unchanged()

    def test_bad_homestead_signature_does_not_hide_other_offers(self):
        self.install_fixture()
        pair=("pengvin","homestead")
        item=replace(c.offer(*pair),size=len(self.old),sha=stamp(self.old))
        with patch.dict(c.OFFERS,{pair:item}):
            c.package(self.paths,*pair).write_bytes(self.old)
            calls=[]
            def public(url,cap):
                calls.append(url)
                if url.startswith(c.HOMESTEAD+"/"):
                    return b"Malformed signature or list"
                return self.get(url,cap)
            result=c.scan(self.paths,public)
        self.assertEqual(result[self.pair].candidate.version,"1.4.2")
        self.assertTrue(result[pair].error)
        self.assertIsNone(result[pair].candidate)
        self.assertFalse(any("attachments" in url or url.startswith(updates.RELEASES) for url in calls))

    def test_untrusted_receipt_cannot_supply_a_route(self):
        self.install_fixture()
        record = json.loads(self.check.proof)
        for wrong in ({"url":"https://example.org/x"},{"version":"../../other"},{"sha256":"FF"*32}):
            with self.assertRaises(core.Problem):
                updates.restore(c.offer(*self.pair),self.pair[0],json.dumps(record|wrong).encode())
        self.unchanged()


if __name__ == "__main__":
    unittest.main()
