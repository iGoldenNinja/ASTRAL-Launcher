"""No network, game data or native mod execution."""
from pathlib import Path
from unittest.mock import patch
import hashlib
import json
import os
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from astral import catalog as c, channel, core, mods


class CatalogTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.paths = core.Paths(*(self.root / p for p in ("cfg", "data", "cache", "state"))).init()
        self.pg = "pengvin"
        self.v = "vodka"
        self.h = "homestead"
        self.w = "random-weather"

    def test_scoped_and_off(self):
        self.assertEqual([i.key for i in c.available(self.v)], [self.h])
        self.assertEqual([i.key for i in c.available(self.pg)], [self.h, self.w])
        for (engine, key), item in c.OFFERS.items():
            self.assertFalse(c.selected(self.paths, engine, key))
            self.assertFalse(c.installed(self.paths, engine, key))
            self.assertRaises(core.Problem, c.enable, self.paths, engine, key, True)
            channel.verify_url(item.url)
        self.assertRaises(core.Problem, c.download, self.paths, self.v, self.w)
        self.assertRaises(core.Problem, c.enable, self.paths, self.v, self.w, True)
        self.assertRaises(core.Problem, c.enable, self.paths, self.v, self.w, False)
        self.assertRaises(core.Problem, c.stage, self.paths, self.v, self.w, self.root)
        self.assertRaises(core.Problem, c.offer, self.pg, "../random-weather")
        self.assertRaises(core.Problem, c.offer, "other", self.h)
        self.assertNotEqual(c.package(self.paths, self.pg, self.h), c.package(self.paths, self.v, self.h))

    def test_no_bad_archive_replaces_existing_file(self):
        path = c.package(self.paths, self.pg, self.w)
        path.write_bytes(b"keep")
        for data in (b"bad", b"X"*c.offer(self.pg,self.w).size):
            self.assertRaises(core.Problem, c.download, self.paths, self.pg, self.w,
                              get=lambda url,size,out,report: out.write(data))
            self.assertEqual(path.read_bytes(),b"keep")
        self.assertFalse(c.selected(self.paths,self.pg,self.w))
        self.assertRaises(core.Problem, c.verify, c.offer(self.v,self.h), b"x")

    def test_mod_policy_and_missing_download(self):
        flag = c.choice(self.paths, self.pg, self.w)
        flag.write_bytes(c.offer(self.pg,self.w).sha.encode())
        self.assertTrue(c.selected(self.paths,self.pg,self.w))
        with patch.dict(os.environ, {"LARP_NO_MODS":"1"}):
            self.assertRaisesRegex(core.Problem, "LARP_NO_MODS", c.enable, self.paths,self.pg,self.w,True)
            with self.assertRaisesRegex(core.Problem, "LARP_NO_MODS"):
                with mods.session(self.paths, self.pg, self.root, False):
                    self.fail()
        with mods.session(self.paths, self.pg, self.root, False, load=False) as empty:
            self.assertFalse((empty/self.w).exists())
            self.assertNotIn(self.w, (empty/".pengvin/state.toml").read_text())
        with mods.session(self.paths, self.v, self.root, False) as empty:
            self.assertIsNone(empty)
        with patch.object(mods,"story"):
            with self.assertRaisesRegex(core.Problem, "Download"):
                with mods.session(self.paths,self.pg,self.root,False):
                    self.fail()
        c.enable(self.paths,self.pg,self.w,False)
        self.assertFalse(flag.exists())

    def test_name_allowlist(self):
        item = c.offer(self.pg, self.h)
        for name in ("homestead/mod.toml", "homestead/libhomestead.so", "homestead/Homestead/a.jpg"):
            c.safe_name(self.pg, item, name)
        for name in ("", "extra.so", "../a", "/tmp/a", "homestead/../a", "homestead/Homestead/other.so",
                     "homestead/Homestead/../a.txt", "homestead/Homestead/a\\b.jpg", "homestead/Homestead//a.png"):
            self.assertRaises(core.Problem,c.safe_name,self.pg,item,name)

    def test_pinned_enabled_state_and_type(self):
        path = c.choice(self.paths, self.pg, self.h)
        path.write_bytes(hashlib.sha256(b"earlier").hexdigest().encode())
        self.assertFalse(c.selected(self.paths, self.pg, self.h))
        self.assertRaises(core.Problem, c.enable, self.paths, self.pg, self.h, "false")
        with patch.object(mods, "policy"), patch.object(c, "read_package"):
            c.enable(self.paths, self.pg, self.h, True)
        self.assertTrue(c.selected(self.paths, self.pg, self.h))
        self.assertFalse(c.selected(self.paths, self.v, self.h))
        c.enable(self.paths, self.pg, self.h, False)

    def test_vodka_repository(self):
        name = "vodka-linux-x86_64.tar.gz"
        page = "https://git.gtahub.st/github/skuza-oss--vodka"
        row = dict(name=name,browser_download_url=page+"/releases/download/v0.9.0/"+name)
        info = dict(draft=False,prerelease=False,tag_name="v0.9.0",html_url=page+"/releases/tag/v0.9.0",assets=[row])
        def get(url):
            self.assertEqual(url,"https://git.gtahub.st/api/v1/repos/github/skuza-oss--vodka/releases/latest")
            return json.dumps(info).encode()
        self.assertIn("New upstream 0.9.0", channel.vodka(get))
        row["browser_download_url"] = "https://example.com/"+name
        self.assertIn("no matching", channel.vodka(get))
        info["html_url"] = "https://example.com/"
        self.assertRaises(core.Problem,channel.vodka,get)
        info["prerelease"] = True
        self.assertRaises(core.Problem,channel.vodka,get)
        self.assertRaises(core.Problem,channel.verify_url,"https://git.gtahub.st.example.com/")
        self.assertRaises(core.Problem,channel.verify_url,"http://git.gtahub.st/")
        with self.assertRaises(core.Problem):
            channel.Redirects().redirect_request(channel.urllib.request.Request(channel.UPSTREAM),
                                                None,302,"",{},page+"/unrelated")
