"""One title vault, shared by both engines. Mutations need the launcher lock."""
from __future__ import annotations
import datetime as dt
from dataclasses import dataclass
from pathlib import Path
import hashlib
import json
import re
import shutil
import struct
import tempfile
import uuid
import os
import zipfile
import stat

from .core import (Problem, require, MIB, private, inventory, copy_files, regular,
                   space, read_bytes, relative_name, digest, parse_json, write_json, sync_dir)

TITLE, XUID = "7952987A", "0009000000000001"
SCID = "00000000-0000-0000-0000-00007952987a"
LIMIT, HISTORY, BUDGET = 512*MIB, 8, 2*1024*MIB
ID = re.compile(r"[0-9]{8}-[0-9]{12}-[0-9a-f]{8}")


def count_label(n):
    return f"{n} save "+("entry" if n==1 else "entries")


def size_label(n):
    if n<1024:
        return f"{n} "+("byte" if n==1 else "bytes")
    if n<MIB:
        return f"{n/1024:.1f} KiB"
    return f"{n/MIB:.2f} MiB"


def container_name(name):
    h = 0xCBF29CE484222325
    base = ""
    for b in name.encode():
        h = (h ^ b) * 0x100000001B3 & ((1 << 64) - 1)
        base += chr(b) if chr(b).isascii() and (chr(b).isalnum() or chr(b) in "-_") else f"%{b:02X}"
    return f"{base[:100]}~{h:016x}"


def manifest(version, *, blobs=False):
    fields, pos = [], 0
    bad = f"An incomplete save was found at {version.parent.name}/{version.name}. Restore a backup or choose another folder."
    require((version/"manifest").is_file(), bad)
    raw = read_bytes(version / "manifest", 512*1024)
    while pos < len(raw):
        require(pos+4 <= len(raw) and len(fields) < 4098, bad)
        length = struct.unpack_from("<I", raw, pos)[0]
        pos += 4
        require(pos+length <= len(raw), bad)
        try:
            fields.append(raw[pos:pos+length].decode())
        except UnicodeError as e:
            raise Problem(bad) from e
        pos += length
    require(len(fields) >= 2 and fields[0] and container_name(fields[0]) == version.parent.name, bad)
    count = len(fields)-2
    require(len(set(fields[2:])) == count, bad)
    expected = {"manifest", *(str(i) for i in range(count))}
    if (version / "blobs").exists():
        require(read_bytes(version/"blobs", 4) == struct.pack("<I", count), bad)
        expected.add("blobs")
    require(set(x.name for x in version.iterdir()) == expected, bad)
    for name in expected:
        regular(version / name)
    if blobs:
        return fields[2:]
    return fields[0], fields[1][:180], count


@dataclass
class Contents:
    files: dict
    slots: list
    size: int

    @property
    def key(self):
        return hashlib.sha256(json.dumps(self.files, sort_keys=True).encode()).hexdigest()


def inspect(root, allow_empty=False):
    require(not root.is_symlink(), "Linked save folders are unsupported.")
    if allow_empty and not root.exists():
        return Contents({}, [], 0)
    # First bound the entire walk and reject links, including inside incomplete slots.
    files = inventory(root, LIMIT, 8192)
    size = sum((root/name).stat().st_size for name in files)
    if allow_empty and not files:
        return Contents({}, [], 0)
    slots, used = [], set()
    for uid in root.iterdir():
        require(uid.name == XUID and uid.is_dir(), "Select a save folder for the local player.")
        for scid in uid.iterdir():
            require(scid.is_dir() and scid.name.casefold() == SCID, "This save belongs to a different title.")
            require(scid.name == SCID, "Choose the lowercase game save ID folder on Linux.")
            for container in scid.iterdir():
                require(container.is_dir(), "Unexpected files beside game save slots.")
                versions = []
                for v in container.iterdir():
                    require(v.is_dir() and re.fullmatch(r"v[1-9][0-9]{0,19}", v.name)
                            and int(v.name[1:]) < 2**64, "Unfinished save or unsupported layout. Close the game and check the source.")
                    name, display, n = manifest(v)
                    versions.append((int(v.name[1:]), name, display, n))
                    used.update(x.relative_to(root).as_posix() for x in v.iterdir())
                if versions:
                    number, name, display, n = max(versions)
                    if n:
                        slots.append((name, display, number))
    require(used == files.keys() and (allow_empty or slots), "No complete ASTRAL saves were found in this folder.")
    return Contents(files, sorted(slots), size)


def locate(p):
    p = Path(p)
    require(p.is_dir() and not p.is_symlink(), "Choose a regular save folder.")
    if p.name == SCID and p.parent.name == XUID:
        p = p.parent
    if p.name == XUID and p.parent.name == "saves":
        p = p.parent
    for suffix in ((TITLE, "saves"), ("saves",), ()):
        candidate = p
        for part in suffix:
            candidate = candidate / part
            require(not candidate.is_symlink(), "Linked save folders are unsupported.")
        if (candidate / XUID / SCID).is_dir():
            return candidate
    raise Problem("Choose the 7952987A folder, its saves folder or the data folder above it.")


def timestamp():
    return dt.datetime.now(dt.timezone.utc).strftime("%Y%m%d-%H%M%S%f")+"-"+uuid.uuid4().hex[:8]


def pack(source, target, content):
    # Single flush for the entire snapshot. The original stays in place until recovery is verified.
    with target.open("xb") as dst:
        with zipfile.ZipFile(dst, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=1) as archive:
            for name in sorted(content.files):
                path = source / name
                regular(path, LIMIT)
                archive.write(path, "saves/"+name)
        dst.flush()
        os.fsync(dst.fileno())
    return digest(target, LIMIT+16*MIB)


def check_archive(path, record, into=None):
    require(digest(path,LIMIT+16*MIB) == record["archive"], "The backup changed. Existing progress has been kept.")
    files, size = {}, 0
    try:
        with zipfile.ZipFile(path, "r") as archive:
            require(0 < len(archive.infolist()) <= 8192, "Unexpected backup file count.")
            for item in archive.infolist():
                require(item.filename.startswith("saves/") and stat.S_ISREG(item.external_attr >> 16)
                        and item.compress_type == zipfile.ZIP_DEFLATED, "Unexpected recovery entry.")
                name = relative_name(item.filename[6:])
                size += item.file_size
                require(size <= LIMIT and name not in files and name.count("/") <= 12, "Unexpected recovery entry.")
                with archive.open(item) as src:
                    if into is None:
                        files[name] = hashlib.file_digest(src,"sha256").hexdigest()
                    else:
                        dest = into / name
                        private(dest.parent)
                        with dest.open("xb") as out:
                            shutil.copyfileobj(src,out)
                        files[name] = digest(dest, LIMIT)
        info = Contents(files, [], size)
        require(size == record["size"] and info.key == record["digest"], "Recovery checksums do not match.")
        if into is not None:
            content = inspect(into)
            require(content.key == info.key, "Incorrect save structure in recovery point.")
            return content
    except (zipfile.BadZipFile, RuntimeError, EOFError) as e:
        raise Problem("Unreadable recovery archive. Existing saves are intact.") from e


class Vault:
    retention = HISTORY + 1
    budget = BUDGET

    def __init__(self, paths):
        self.root = paths.shared / TITLE / "saves"
        self.history = paths.backups
        self.parent = self.root.parent

    def init(self):
        private(self.parent.parent)
        private(self.parent)
        private(self.history)

    def recover(self):
        self.init()
        old, staged = self.parent / ".previous", self.parent / ".incoming"
        for folder in (self.root, old, staged):
            require(not folder.is_symlink() and (not folder.exists() or folder.is_dir()),
                    "Unexpected entry in the shared save folder. No recovery was attempted.")
        needed = old.exists() or staged.exists()
        if old.exists():
            if not self.root.exists():
                old.rename(self.root)
            else:
                # A crash after committing an import. The old tree has a separate verified snapshot.
                inspect(self.root)
                shutil.rmtree(old)
        if staged.exists():
            shutil.rmtree(staged)
        if needed:
            sync_dir(self.parent)

    def history_list(self):
        rows = []
        for p in sorted(self.history.iterdir(), reverse=True):
            if not ID.fullmatch(p.name):
                continue
            require(p.is_dir() and not p.is_symlink(), "A recovery point is unreadable.")
            meta = parse_json(read_bytes(p / "info.json", 16384))
            require(isinstance(meta, dict) and meta.get("id") == p.name and
                    type(meta.get("size")) is int and 0 <= meta["size"] <= LIMIT
                    and isinstance(meta.get("label"), str) and type(meta.get("slots")) is int
                    and isinstance(meta.get("archive"), str) and re.fullmatch("[0-9a-f]{64}", meta["archive"])
                    and isinstance(meta.get("digest"), str) and re.fullmatch("[0-9a-f]{64}", meta["digest"]),
                    "Cannot read a backup record. All data has been kept.")
            rows.append(meta)
        return rows

    def backup(self, label, protect=""):
        self.recover()
        content = inspect(self.root, allow_empty=True)
        if not content.files:
            return None
        old = self.history_list()
        if old and old[0]["digest"] == content.key:
            check_archive(self.history / old[0]["id"] / "saves.zip", old[0])
            return old[0]
        ident = timestamp()
        meta = dict(id=ident, size=content.size, slots=len(content.slots), digest=content.key,
                    label=label if old else "First recovery copy")
        space(self.history, content.size)
        with tempfile.TemporaryDirectory(dir=self.history, prefix=".backup-") as temp:
            tree = Path(temp)
            meta["archive"] = pack(self.root, tree/"saves.zip", content)
            check_archive(tree/"saves.zip", meta)
            require(content.key == inspect(self.root, True).key,
                    "Saves changed while backing up. Close the game first.")
            write_json(tree/"info.json", meta)
            tree.rename(self.history / ident)
            sync_dir(self.history)
        # Keep the first recovery point permanently. Only the launcher's named rolling copies expire.
        keep = {ident, protect}
        if old:
            keep.add(old[-1]["id"])
        while len(old) + 1 > self.retention or sum(r["size"] for r in old)+content.size > self.budget:
            expired = next((r for r in reversed(old) if r["id"] not in keep), None)
            require(expired, "Move older backups to a separate drive before continuing.")
            path = self.history / expired["id"]
            require(set(p.name for p in path.iterdir()) == {"info.json", "saves.zip"}
                    and digest(path/"saves.zip", LIMIT+16*MIB) == expired["archive"],
                    "An old backup changed. Move it outside the recovery folder to preserve it.")
            shutil.rmtree(path)
            old.remove(expired)
        return meta


    def import_from(self, folder):
        source = locate(folder)
        self.recover()
        require(not source.resolve().is_relative_to(self.parent.resolve()), "This is already the shared save folder.")
        content = inspect(source)
        self._replace(source, content, "Before import")
        return content

    def restore(self, ident):
        require(ID.fullmatch(ident), "Choose a recovery point from the list.")
        self.recover()
        record = next((r for r in self.history_list() if r["id"] == ident), None)
        require(record, "That recovery point is no longer available.")
        archive = self.history / ident / "saves.zip"
        space(self.history, record["size"]*2)
        with tempfile.TemporaryDirectory(dir=self.history,prefix=".read-") as scratch:
            source = Path(scratch)
            content = check_archive(archive, record, source)
            self._replace(source, content, "Before restore", ident)
            return content

    def _replace(self, source, content, label, protect=""):
        stage, old = self.parent / ".incoming", self.parent / ".previous"
        damaged = False
        try:
            current = inspect(self.root, True)
        except Problem:
            # Only an explicit restore can replace damaged progress. Retain it for manual recovery.
            if not protect:
                raise
            damaged = True
            current = None
        if current is not None:
            if current.key == content.key:
                return
            self.backup(label, protect)
        space(self.parent, content.size)
        try:
            copy_files(source, stage, content.files)
            require(inspect(stage).key == content.key == inspect(source).key,
                    "The source changed while importing. Close other games first.")
            if damaged:
                retained = self.history / ("damaged-"+timestamp())
                self.root.rename(retained)
                sync_dir(self.history)
            elif self.root.exists():
                require(inspect(self.root, True).key == current.key, "Your progress changed while importing.")
                self.root.rename(old)
            sync_dir(self.parent)
            stage.rename(self.root)
            sync_dir(self.parent)
            require(inspect(self.root).key == content.key, "Recovery verification failed.")
            if old.exists():
                shutil.rmtree(old)
        except Exception:
            if not self.root.exists():
                if old.exists():
                    old.rename(self.root)
                elif damaged and 'retained' in locals() and retained.exists():
                    retained.rename(self.root)
            raise
        finally:
            if stage.exists():
                shutil.rmtree(stage)
