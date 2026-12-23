"""Opt-in mod library. The engines see a new, private set for each launch."""
from __future__ import annotations
from contextlib import contextmanager
from pathlib import Path
import json
import os
import re
import shutil
import tempfile
import tomllib

from . import ENGINES, catalog
from .core import (ROOT, MIB, GAME_EXE, TITLE_SHA, Problem, atomic, read_bytes, parse_json,
                   require, regular, private, write_json, digest, inventory, copy_files, space)
from .pins import PINS

SEED = b"Astral1 0 0 1 1 0 0 1\nstash\nclear\nrecord\nrepair\nheal\nwaypoint\nspawn\nskies\ntime\n"
NAME = re.compile(r"[A-Za-z0-9_-][A-Za-z0-9._ -]{0,89}")
HIDE = {"astral", "libastral", "vicehook", "kerosene", "cheat-menu"}
POLICY = "Native mods are disabled by LARP_NO_MODS. Start without that override to use mods."


def mod_path(paths, engine):
    require(engine in ENGINES, "Choose a library.")
    return paths.data / "library" / engine


def policy(engine):
    if os.environ.get("LARP_NO_MODS", "").strip() == "1":
        raise Problem(POLICY)
    require(engine != "vodka" or not os.environ.get("LARP_MODS_DIR"),
            "A custom LARP_MODS_DIR is set. Clear it before loading mods from ASTRAL.")


def story(game, engine):
    policy(engine)
    require(digest(game/GAME_EXE, 256*MIB) == TITLE_SHA,
            "Selected story mods require game 1.0.2.1. Disable them or choose that version.")


def _file_kind(p, engine):
    require(NAME.fullmatch(p.name), "Use a simple package or library name.")
    if engine == "vodka":
        require(p.suffix.lower() in (".dll", ".asi"), "VODKA accepts individual .dll or .asi mods.")
    else:
        require(p.suffix == ".so", "PengVIn accepts a Linux .so or a folder with mod.toml.")
    size = regular(p, 256*MIB).st_size
    with p.open("rb") as f:
        header = f.read(64)
        if engine == "vodka":
            require(len(header) == 64 and header[:2] == b"MZ", "Choose a Windows x64 plugin.")
            offset = int.from_bytes(header[60:64], "little")
            require(offset <= size-24, "Incomplete Windows mod file.")
            f.seek(offset)
            h = f.read(24)
            require(h[:6] == b"PE\0\0\x64\x86" and h[23] & 32, "Choose a Windows x64 DLL or ASI plugin.")
        else:
            require(header[:6] == b"\x7fELF\x02\x01" and header[16:20] == b"\x03\0\x3e\0",
                    "Choose a 64-bit Linux library for x86-64.")
    require(p.stem.casefold() not in HIDE, "This name is reserved for the built-in trainer or its loader.")


def _inspect(p, engine):
    require(engine in ENGINES and NAME.fullmatch(p.name) and not p.is_symlink(), "Choose a regular mod file or package.")
    if p.is_dir():
        require(engine == "pengvin" and (p/"mod.toml").is_file(), "Drop a PengVIn package folder containing mod.toml.")
        files = inventory(p, 256*MIB, 1024)
        require(p.name.casefold() not in HIDE, "That package conflicts with the trainer.")
        try:
            meta = tomllib.loads(read_bytes(p/"mod.toml", 64*1024).decode())
        except (ValueError, UnicodeError, RecursionError) as exc:
            raise Problem("Invalid PengVIn mod.toml.") from exc
        require(isinstance(meta.get("library"), str) and NAME.fullmatch(meta["library"])
                and meta["library"] in files, "A package must name one local .so library.")
        require(meta.get("network", False) is False, "The story mod library supports offline packages only.")
        require(re.fullmatch(r"1\.[0-4]", str(meta.get("abi", "1.0"))), "This package needs a different PengVIn mod API.")
        _file_kind(p/meta["library"], engine)
        return p.name, {p.name+"/"+n: sha for n, sha in files.items()}
    _file_kind(p, engine)
    return p.stem, {p.name: digest(p)}


def add(paths, engine, selected):
    src = Path(selected)
    key, files = _inspect(src, engine)
    root = private(mod_path(paths, engine))
    require(not any(p.name.casefold() == key.casefold() for p in root.iterdir()),
            "This mod is already in your library. Remove the old copy before replacing it.")
    space(root, sum((src.parent/name).stat().st_size for name in files))
    with tempfile.TemporaryDirectory(dir=root, prefix=".import-") as temp:
        d = Path(temp)
        copy_files(src.parent, d/"package", files)
        write_json(d/"entry.json", {"id":key, "file":src.name, "enabled":False, "bytes":files})
        d.rename(root / key)
    return key


def get(paths, engine, key):
    require(NAME.fullmatch(key), "Choose a listed mod.")
    folder = mod_path(paths, engine)/key
    require(folder.is_dir() and not folder.is_symlink(), "Missing or linked mod folder.")
    row = parse_json(read_bytes(folder/"entry.json", MIB))
    require(isinstance(row, dict) and row.get("id") == key and isinstance(row.get("file"), str)
            and NAME.fullmatch(row["file"]) and type(row.get("enabled")) is bool and isinstance(row.get("bytes"), dict),
            "Invalid mod entry. Reimport this package.")
    return row


def entries(paths, engine):
    root = private(mod_path(paths, engine))
    return [get(paths, engine, p.name) for p in sorted(root.iterdir()) if not p.name.startswith(".")]


def verify(paths, engine, row):
    folder = mod_path(paths, engine)/row["id"]/"package"
    require(inventory(folder, 256*MIB, 1100) == row["bytes"] and
            _inspect(folder/row["file"], engine) == (row["id"], row["bytes"]),
            f"{row['id']} changed since import. Reimport the trusted original.")
    return folder


def enable(paths, engine, key, on):
    row = get(paths, engine, key)
    if on:
        policy(engine)
        verify(paths, engine, row)
    row["enabled"] = bool(on)
    write_json(mod_path(paths, engine)/key/"entry.json", row)


def remove(paths, engine, key):
    row = get(paths, engine, key)
    # A removal only detaches our copy. The user's original mod and preferences survive.
    root = mod_path(paths, engine)
    dest = private(paths.data / "removed-mods")
    target = Path(tempfile.mkdtemp(dir=dest, prefix=engine+"-"))
    (root / row["id"]).rename(target/row["id"])


def validated_prefs(p):
    value = read_bytes(p, 5199)
    require(value.startswith(b"Astral1 ") and all(32 <= b < 127 or b in (9,10,13) for b in value),
            "Unrecognized trainer preferences. Original preferences retained.")
    return value


def trainer_into(paths, engine, dest):
    prefix = "payload/trainer/mods/" if engine == "vodka" else "payload/pengvin/Astral/"
    subset = {k[len(prefix):]:v for k,v in PINS.items() if k.startswith(prefix)}
    require(len(subset) == (6 if engine == "vodka" else 5), "Trainer package is incomplete.")
    target = dest if engine == "vodka" else dest/"Astral"
    copy_files(ROOT/prefix, target, subset)
    prefs = dest / ("Astral" if engine == "vodka" else ".pengvin/data/Astral") / "preferences.txt"
    saved = paths.data / "trainer" / "preferences.txt"
    atomic(prefs, validated_prefs(saved) if saved.exists() else SEED)
    return prefs, saved


@contextmanager
def session(paths, engine, game, trainer, load=True):
    enabled = [row for row in entries(paths, engine) if row["enabled"]] if load else []
    trainer = bool(load and trainer)
    picks = [i for i in catalog.available(engine) if load and catalog.selected(paths, engine, i.key)]
    if enabled or trainer or picks:
        policy(engine)
    if trainer or picks:
        story(game, engine)
    if picks:
        reserved = {s.casefold().replace("_", "-") for item in picks for s in (item.key, Path(item.library).stem)}
        for row in enabled:
            names = {row["id"], *(Path(n).stem for n in row["bytes"])}
            require(not any(n.casefold().replace("_", "-") in reserved for n in names),
                    "Disable the duplicate in your mod library before launching.")
    if trainer:
        # Two native loaders or unknown ASIs beside ViceHook must never be activated implicitly.
        require(not enabled, "Disable the other mods for this engine before using the trainer. Their files will stay in your library.")
    if not (enabled or trainer or picks) and engine == "vodka":
        yield None
        return
    parent = private(paths.data / "sessions")
    with tempfile.TemporaryDirectory(prefix=engine+"-", dir=parent) as folder:
        dest = Path(folder)
        prefs = trainer_into(paths, engine, dest) if trainer else None
        for item in picks:
            catalog.stage(paths, engine, item.key, dest)
        for row in enabled:
            src = verify(paths, engine, row)
            copy_files(src, dest, row["bytes"])
        if engine == "pengvin":
            # Suppress upstream implicit migration. Only explicitly opted-in packages are staged.
            ids = ["Astral"] if trainer else [row["id"] for row in enabled]
            ids.extend(item.key for item in picks)
            state = "[enabled]\n"+"".join(json.dumps(key)+" = true\n" for key in ids)
            atomic(dest/".pengvin/state.toml", state.encode())
        try:
            yield dest
        finally:
            if any(item.key == "homestead" for item in picks):
                catalog.keep_log(paths, engine, dest)
            if prefs and prefs[0].exists():
                atomic(prefs[1], validated_prefs(prefs[0]))
