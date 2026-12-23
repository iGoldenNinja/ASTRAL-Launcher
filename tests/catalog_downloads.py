"""Explicit network and staging checks, with a disposable profile and no game."""
from pathlib import Path
import os
import sys
import tempfile
import tomllib
from unittest.mock import patch

sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from astral import catalog, core, mods


def test(paths):
    assert not os.environ.get("LARP_MODS_DIR") and os.environ.get("LARP_NO_MODS") != "1"
    pg, vodka, h, w = "pengvin", "vodka", "homestead", "random-weather"
    for (engine,key), item in catalog.OFFERS.items():
        print("Checking",engine,key,flush=True)
        assert not catalog.selected(paths,engine,key)
        catalog.download(paths,engine,key)
        assert not catalog.selected(paths,engine,key)
        assert core.digest(catalog.package(paths,engine,key)) == item.sha
        assert catalog.installed(paths,engine,key,display=True)
        catalog.enable(paths,engine,key,True)
        print(item.sha,flush=True)
    with patch.object(mods,"story") as story:
        with mods.session(paths,pg,None,True) as root:
            state = tomllib.loads((root/".pengvin/state.toml").read_text())["enabled"]
            assert state == {"Astral": True, h: True, w: True}
            assert (root/"homestead/libhomestead.so").is_file()
            assert (root/"random-weather/librandom_weather.so").is_file()
            assert not (root/"homestead.dll").exists()
            assert not (root/"Astral.asi").exists()
            (root/".pengvin/data/homestead/record").write_text("keep")
            (root/".pengvin/data/random-weather/config").write_text("persist")
            (root/"homestead/Homestead/homestead.log").write_text("diagnostic only")
        assert not root.exists()
        assert (paths.state/"homestead-pengvin.log").read_text() == "diagnostic only"
        with mods.session(paths,vodka,None,False) as root:
            assert (root/"homestead.dll").is_file()
            assert (root/"Homestead/README.md").is_file()
            assert not (root/"Astral.asi").exists()
            assert not list(root.rglob("*.so"))
            assert not (root/w).exists()
        with mods.session(paths,pg,None,True,load=False) as root:
            assert not list(root.rglob("*.so")) and not (root/w).exists()
        assert story.call_count == 2
        catalog.enable(paths,pg,h,False)
        with mods.session(paths,pg,None,False) as root:
            assert not (root/h).exists() and (root/w).is_dir()
            assert (root/".pengvin/data/random-weather/config").read_text() == "persist"
        catalog.enable(paths,pg,w,False)
        catalog.enable(paths,pg,h,True)
        with mods.session(paths,pg,None,False) as root:
            assert (root/h).is_dir() and not (root/w).exists()
            assert (root/".pengvin/data/homestead/record").read_text() == "keep"
        catalog.enable(paths,pg,h,False)
        with mods.session(paths,pg,None,False) as root:
            assert not list(root.rglob("*.so"))
        assert catalog.selected(paths,vodka,h)
        catalog.enable(paths,vodka,h,False)
        with mods.session(paths,vodka,None,False) as root:
            assert root is None
        archive = catalog.package(paths,pg,w)
        with archive.open("r+b") as f:
            f.write(b"X")
        assert not catalog.installed(paths,pg,w,display=True)
        try:
            catalog.enable(paths,pg,w,True)
        except core.Problem:
            pass
        else:
            raise AssertionError("Modified package accepted")
        assert not catalog.selected(paths,pg,w)
    print("PASS opt-in, staging, cross-engine switch, trainer, disable, data, tamper rejection")


if __name__ == "__main__":
    if sys.argv[1:] != ["--download"] or os.geteuid()==0:
        sys.exit("Run as a regular user with --download for the three publisher downloads.")
    with tempfile.TemporaryDirectory(prefix="ASTRAL catalogue ") as d:
        test(core.Paths(*(Path(d)/n for n in ("cfg","data","cache","state"))).init())
