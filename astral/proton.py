"""Optional opt-in, user-local GE-Proton and umu from their pinned upstream releases."""
from dataclasses import dataclass
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile

from . import channel
from .core import MIB, digest, private, relative_name, require, sync_dir, space, Problem

GE = "GE-Proton11-17-x86_64"
UMU = "1.4.4"
PIN = GE + "-umu-" + UMU
PROTON_SHA = "22266510682fb81eb3172faa9d8846bc2e6f0c02c1306e7eaa0ad43aca0ed5e3"
UMU_SHA = "d0005a58602041229cc467dab03dc0c0b9e8cce09a8145b16b7683244cf17804"


@dataclass(frozen=True)
class Archive:
    base: str
    address: str
    sha256: str
    size: int
    count: int
    expanded: int


PACKS = (
    Archive("umu","https://github.com/Open-Wine-Components/umu-launcher/releases/download/1.4.4/umu-launcher-1.4.4-zipapp.tar",
            "eb590691841f7fad3fc3ad8fd5db4ccb87849fe7948e62b28ece7a4ee48cc851",430080,3,419388),
    Archive(GE,"https://github.com/GloriousEggroll/proton-ge-custom/releases/download/GE-Proton11-17/GE-Proton11-17-x86_64.tar.gz",
            "2ea856b78585da26858095001c2f41daae4b418c024d26aa752e7b260fe94c78",598770705,9072,1643624707),
)


def location(paths):
    return paths.data / "runners" / PIN


def checked(folder):
    umu, proton = folder/"umu/umu-run", folder/GE/"proton"
    for program, expected in ((umu,UMU_SHA),(proton,PROTON_SHA)):
        require(program.resolve() == program and program.is_file() and os.access(program,os.X_OK)
                and digest(program,2*MIB) == expected,
                "Set up ASTRAL’s local Proton runner or select your own compatibility layer.")
    return umu.parent, proton.parent


def ready(paths):
    try:
        checked(location(paths))
        return True
    except (Problem,OSError):
        return False


def _extract(archive, spec, folder):
    """The GE tree uses relative symlinks. Materialize links last, never as write parents."""
    require(archive.stat().st_size == spec.size and digest(archive) == spec.sha256,
            "The compatibility download did not match its pinned checksum. No installation was made.")
    links, seen, total = [], set(), 0
    with tarfile.open(archive, "r:*") as tar:
        for m in tar:
            name = relative_name(m.name)
            require((name == spec.base or name.startswith(spec.base+"/")) and name not in seen
                    and len(seen) < spec.count, "Unexpected file in the compatibility archive.")
            seen.add(name)
            p = folder / name
            if m.isdir():
                p.mkdir(parents=True, exist_ok=True, mode=0o700)
            elif m.issym():
                require(m.linkname and not m.linkname.startswith("/") and "\\" not in m.linkname
                        and (p.parent/m.linkname).resolve().is_relative_to(folder/spec.base), "Unexpected link target.")
                links.append((p,m.linkname))
            else:
                total += m.size
                require(m.isfile() and not m.issparse() and total <= spec.expanded, "Unexpected archive member.")
                p.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
                with tar.extractfile(m) as stream, p.open("xb") as out:
                    shutil.copyfileobj(stream,out,1024*512)
                require(p.stat().st_size==m.size,"Incomplete runner extraction.")
                p.chmod(0o700 if m.mode & 0o111 else 0o600)
    require(total==spec.expanded and len(seen)==spec.count,"Unexpected version of the compatibility archive.")
    for p,target in links:
        p.symlink_to(target)
    for p,_ in links:
        require(p.resolve(strict=True).is_relative_to(folder/spec.base), "Unexpected compatibility link.")


def setup(paths, report, get=channel.fetch):
    target = location(paths)
    store = private(target.parent)
    if target.exists():
        checked(target)
        return "Proton and umu are already installed."
    space(store,4096*MIB)
    with tempfile.TemporaryDirectory(prefix=".install-",dir=store) as d:
        temp = Path(d)
        stage = private(temp/"content")
        for spec in PACKS:
            report("Downloading "+spec.base+"…")
            last = None
            def show(line):
                nonlocal last
                percent = line.rsplit(" ",1)[-1]
                if percent != last:
                    last = percent
                    report("Downloading "+spec.base+" · "+percent)
            archive = temp/"download"
            with archive.open("xb") as out:
                count = get(spec.address,spec.size,out,show)
            require(count == spec.size,"The connection closed early. Try again.")
            report("Verifying and extracting "+spec.base+"…")
            _extract(archive,spec,stage)
            archive.unlink()
        u,_ = checked(stage)
        # This checks the zipapp itself without provisioning Steam Runtime or a game prefix.
        test = subprocess.run([str(u/"umu-run"),"--version"],capture_output=True,text=True,timeout=75,
                              env={**os.environ,"PYTHONNOUSERSITE":"1","PYTHONDONTWRITEBYTECODE":"1"})
        require(test.returncode==0 and UMU in test.stdout+test.stderr, "umu did not pass its local startup test.")
        stage.rename(target)
        sync_dir(store)
    return "GE-Proton and umu are ready. Check the shader compiler before you play."
