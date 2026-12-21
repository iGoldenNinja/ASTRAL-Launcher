"""Check bundled binaries before use. Extract only the reviewed VODKA runtime."""
from pathlib import Path
import hashlib
import os
import shutil
import tarfile
import tempfile

from . import VODKA
from .core import (ROOT, MIB, digest, inventory, require, private, space, relative_name,
                   sync_dir, Problem)
from .pins import PINS

ARCHIVE = "payload/vodka-linux-x86_64.tar.gz"
PENGVIN_EXE = "payload/pengvin/pengvin"
CORE = "f48d913f99a127c7f398f8f8f375a77fc6ed1d9192754c05b188052cdefda0a5"
COMPILER = "3e56c1a0867aa04cbca948b3664fcac5d51275865cd044a45a3fd6ce636ee914"


def verified(name):
    p = ROOT/name
    require(p.resolve() == p and digest(p, 256*MIB) == PINS[name],
            f"Changed component {name}. Reinstall from a verified ASTRAL archive.")
    return p


def verify_all():
    for name in PINS:
        verified(name)
    actual = inventory(ROOT/"payload")
    expected = {k[8:]:v for k,v in PINS.items() if k.startswith("payload/")}
    require(actual == expected, "Extra or missing runtime files. Extract to a new folder.")
    require(os.access(ROOT/PENGVIN_EXE, os.X_OK), "Extract ASTRAL to a Linux filesystem that allows programs to run.")
    return len(PINS)


def vodka_dir(paths):
    return paths.data / "runtimes" / ("vodka-"+VODKA+"-"+PINS[ARCHIVE][:12])


def _contents(archive, dest=None):
    hashes, total = {}, 0
    for member in archive:
        rel = relative_name(member.name)
        require(rel == "vodka" or rel.startswith("vodka/"), "Incorrect VODKA archive layout.")
        if member.isdir():
            continue
        require(member.isfile() and not member.issparse(), "Unsupported runtime archive entry.")
        name = relative_name(rel.removeprefix("vodka/"))
        if name == "vodka-launcher":
            continue  # The stock UI stays in the unchanged upstream archive.
        total += member.size
        require(name not in hashes and len(hashes) < 400 and total <= 128*MIB, "Unexpected VODKA runtime size.")
        with archive.extractfile(member) as f:
            if dest is None:
                hashes[name] = hashlib.file_digest(f, "sha256").hexdigest()
            else:
                p = dest / name
                private(p.parent)
                with p.open("xb") as out:
                    shutil.copyfileobj(f, out)
                hashes[name] = digest(p)
    require(hashes.get("vodka.exe") == CORE and len(hashes) == 196
            and {"linux/common.sh", "linux/run.sh", "linux/setup.sh"} <= hashes.keys(),
            "Incomplete VODKA runtime.")
    if dest is not None:
        # Finish sequential writes first, then flush files and directories together.
        for rel in hashes:
            with (dest/rel).open("rb") as f:
                os.fsync(f.fileno())
        for sub in sorted((p for p in dest.rglob("*") if p.is_dir()),key=lambda p: -len(p.parts)):
            sync_dir(sub)
        sync_dir(dest)
    return hashes


def vodka(paths):
    src = verified(ARCHIVE)
    target = vodka_dir(paths)
    private(target.parent)
    require(not target.is_symlink(), "Linked VODKA installation. Choose a clean data directory.")
    if not target.exists():
        space(target.parent, 128*MIB)
        with tempfile.TemporaryDirectory(dir=target.parent, prefix=".extract-") as d:
            stage = Path(d)
            with tarfile.open(src, "r:gz") as tar:
                _contents(tar, stage)
            stage.rename(target)
            sync_dir(target.parent)
    with tarfile.open(src, "r:gz") as tar:
        expected = _contents(tar)
    actual = inventory(target, 256*MIB)
    if "d3dcompiler_47.dll" in actual:
        expected["d3dcompiler_47.dll"] = COMPILER
    require(actual == expected and not (target/"mods").exists(),
            "Unexpected files in the VODKA runtime. Move custom files out and use Mods instead.")
    return target
