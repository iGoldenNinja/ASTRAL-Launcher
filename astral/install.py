"""Versioned, read-only-on-use software; the update contains no writable user state."""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import subprocess
import tarfile
import tempfile

from . import VERSION
from .core import (Problem, ROOT, MIB, atomic, require, private, inventory, digest, sync_dir,
                   parse_json, read_bytes, relative_name, space, write_json)
from . import channel as ch

PROGRAMS = {"ASTRAL.sh", "payload/pengvin/pengvin"}
FILES = PROGRAMS | {"launch.py","README.md","FIRST-STEPS.md","LICENSE"}
DIRECTORIES = {"assets","astral","payload","notices"}


def tree_id(files):
    return hashlib.sha256(json.dumps(files, sort_keys=True, separators=(",",":")).encode()).hexdigest()


def allowed(name):
    relative_name(name)
    return (name in FILES or "/" in name and name.split("/",1)[0] in DIRECTORIES) and \
           all(not part.startswith(".") and part != "__pycache__" for part in name.split("/"))


def unpack(archive, root):
    seen, total, pending = set(), 0, []
    with tarfile.open(archive, mode="r:gz") as tar:
        for f in tar:
            require(f.isfile() and f.name.startswith("ASTRAL/") and not f.issparse(),
                    "Linux releases contain regular files only.")
            name = f.name[7:]
            total += f.size
            require(allowed(name) and name.casefold() not in seen and 0 <= f.size <= 256*MIB
                    and total <= 512*MIB and len(seen) < 2048, "Unexpected package content.")
            seen.add(name.casefold())
            p = root / name
            private(p.parent)
            with tar.extractfile(f) as src, p.open("xb") as out:
                os.fchmod(out.fileno(), 0o700 if name in PROGRAMS else 0o600)
                copied = 0
                while block := src.read(1024*512):
                    copied += len(block)
                    out.write(block)
                require(copied == f.size, "Truncated update.")
                pending.append(p)
    require({x.casefold() for x in FILES} <= seen, "Missing ASTRAL release files.")
    for p in pending:
        with p.open("rb") as f:
            os.fsync(f.fileno())
    for p in sorted((p for p in root.rglob("*") if p.is_dir()),key=lambda p: -len(p.parts)):
        sync_dir(p)
    sync_dir(root)


def verify_tree(root, m):
    require(not root.is_symlink() and root.is_dir(), "Missing Linux installation.")
    files = inventory(root)
    require(FILES <= files.keys() and all(allowed(n) for n in files)
            and tree_id(files) == m["tree"] and files.get("astral/release.pub") == ch.KEY_HASH,
            "Update files differ from the signed inventory. Staying with your current version.")
    for n in PROGRAMS:
        require(os.access(root/n, os.X_OK), "Use an executable Linux filesystem for ASTRAL.")


def proof(paths, v):
    ch.version(v)
    return paths.data / "releases" / (v+".json")


def entry(paths, v):
    ch.version(v)
    return paths.data / "releases" / v


def installed(paths, v):
    root = entry(paths, v)
    m = ch.decode(read_bytes(proof(paths, v), 32768))
    require(m["version"] == v and root.resolve() == root, "Incorrect release location.")
    verify_tree(root, m)
    return root


def pointers(paths):
    p = paths.data / "active.json"
    if not p.exists():
        return {"current":None, "previous":None}
    data = parse_json(read_bytes(p,4096))
    require(isinstance(data, dict) and data.keys() == {"current","previous"}, "Unexpected update record.")
    for v in data.values():
        if v is not None:
            ch.version(v)
    return data


def selected(paths):
    """Only follow a newer signed installation, never one from an arbitrary path."""
    ptr = pointers(paths)
    curr = ptr["current"]
    if curr and ch.version(curr) > ch.version(VERSION):
        return installed(paths, curr)
    return None


def stage(paths, notice, report=lambda msg:None, get=ch.fetch):
    m = ch.decode(notice)
    v = m["version"]
    ptr = pointers(paths)
    require(ch.version(v) > max(ch.version(VERSION),ch.version(ptr["current"] or VERSION)),
            "Only newer Linux releases can use the update channel.")
    ch.github(m, get)
    store = private(paths.data / "releases")
    space(store, m["size"]+512*MIB)
    dest = entry(paths, v)
    with tempfile.TemporaryDirectory(prefix=".update-", dir=store) as d:
        archive = Path(d)/"download"
        new = private(Path(d)/"extracted")
        with archive.open("xb") as out:
            n = ch.download_release(m, out, report, get)
        require(n == m["size"] and digest(archive) == m["sha256"],
                "Download checksum mismatch. The working version is unchanged.")
        report("Verifying the release…")
        unpack(archive, new)
        verify_tree(new, m)
        # Prove the interpreter, GTK bindings, engine pins and target version before switching.
        check = subprocess.run(["/usr/bin/python3", "-I", "-B", str(new/"launch.py"), "--self-test"],
                               cwd=new, capture_output=True, timeout=150, text=True)
        require(check.returncode == 0 and check.stdout.strip() == f"ASTRAL Linux {v} OK",
                "New launcher self-test failed. The working version is unchanged.")
        verify_tree(new, m)
        if dest.exists():
            verify_tree(dest, m)  # A verified interrupted stage can be finished.
        else:
            new.rename(dest)
            sync_dir(store)
        atomic(proof(paths,v), notice)
    installed(paths, v)
    # active.json is the only commit. The running app, saves, settings, caches and older trees stay in place.
    write_json(paths.data/"active.json", {"current":v,"previous":ptr["current"]})
    return v


def undo(paths):
    ptr = pointers(paths)
    require(ptr["current"], "Start the original copy to use this version.")
    previous = ptr["previous"]
    if previous:
        installed(paths, previous)
    write_json(paths.data/"active.json", {"current":previous, "previous":None})
    return previous


def managed_copy(paths):
    return ROOT.is_relative_to((paths.data / "releases").resolve())


def desktop(paths):
    """A launcher menu entry for this copy, never system-wide and never on login."""
    require(not managed_copy(paths), "Use your original launcher shortcut. It follows updates and rollbacks.")
    directory = paths.data.parent / "applications"
    private(directory)
    exe, icon = ROOT / "ASTRAL.sh", ROOT / "assets/horizon-star.svg"
    require(not any(ch in str(exe) for ch in '"\n\r\0`$\\'), "Extract to a simpler folder path before adding a menu entry.")
    line = str(exe).replace("%","%%")
    text = f"""[Desktop Entry]
Type=Application
Name=ASTRAL
GenericName=Linux Game Launcher
Comment=Choose an engine and manage your local game library
Exec="{line}"
Icon={icon}
Terminal=false
Categories=Game;
StartupWMClass=ASTRAL
"""
    path = directory/"dev.astral.Linux.desktop"
    if path.exists():
        require("StartupWMClass=ASTRAL" in read_bytes(path,16384).decode(), "A different menu entry already uses that name.")
    atomic(path, text.encode(), 0o644)
    return path
