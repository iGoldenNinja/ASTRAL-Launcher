"""Local startup choices. Only Play selects a different engine data directory.

The launcher holds Paths.exclusive until the child closes. One separate story
is used by both engines. Neither that directory nor the main vault is a link.
"""
from __future__ import annotations
from dataclasses import asdict, dataclass
import hashlib
import json
from pathlib import Path
import re
import struct
import tempfile
import time
import unicodedata
import uuid

from . import saves
from .core import (MIB, Problem, copy_files, parse_json, private,
                   read_bytes, regular, require, space, sync_dir, write_json)

MAX_STORIES = 32
SEED_LIMIT = 128 * MIB
STORY = re.compile(r"story-[a-f0-9]{12}")
PIN = re.compile(r"slot-[a-f0-9]{64}")
SARC = re.compile(r"SARC([0-9]{4})")
MISSING = "Your selected save is missing or changed. Open Saves to choose a new start."
FULL = "All 32 story spaces are in use. Choose Latest or continue an existing story in Saves."
MAIN = "latest"
EXTRAS = ("Player", "SettingsProfileSettings")


def text(value):
    if not isinstance(value, str):
        return ""
    return " ".join("".join(c for c in value if not unicodedata.category(c).startswith("C")).split())[:128]


def folder(path):
    """Check each private path component before descending. Never recreate a missing story."""
    require(path.is_dir() and not path.is_symlink(), MISSING)
    return private(path)


def presentation(version, fallback):
    """Decode known v6 header fields only. A missing header never invents a mission."""
    names = saves.manifest(version, blobs=True)
    if "Save Game Header" in names and "Save Game Data" in names:
        header = version / str(names.index("Save Game Header"))
        data = version / str(names.index("Save Game Data"))
        if regular(header).st_size == 296:
            raw = read_bytes(header, 296)
            if len(raw) == 296:
                kind, size = struct.unpack_from("<II", raw)
                stamp, = struct.unpack_from("<Q", raw, 16)
                if kind == 6 and size == regular(data).st_size and 946684800 <= stamp <= 4102444800:
                    try:
                        return text(raw[36:].decode("utf-16le").partition("\x00")[0]), stamp
                    except UnicodeError:
                        pass
    return text(fallback), int(regular(version/"manifest").st_mtime)


@dataclass(frozen=True)
class Choice:
    selected: str = MAIN
    source: str = MAIN
    label: str = "Latest"


@dataclass(frozen=True)
class Slot:
    key: str
    source: str
    name: str
    title: str
    stamp: int

    @property
    def category(self):
        number = int(self.name[4:])
        return "Autosave" if number == 15 else f"Manual {number+1:02d}"

    @property
    def label(self):
        return self.category + (" · "+self.title if self.title else "")


def slots(root, content, source=MAIN):
    """Bind a choice to all bytes of its active version, independently of mtime."""
    rows = []
    for name, display, version in content.slots:
        if not SARC.fullmatch(name):
            continue
        rel = Path(saves.XUID)/saves.SCID/saves.container_name(name)/("v"+str(version))
        title, stamp = presentation(root/rel, display)
        active = [(n,h) for n,h in content.files.items() if n.startswith(rel.as_posix()+"/")]
        require(active, MISSING)
        key = hashlib.sha256(json.dumps([source, sorted(active)]).encode()).hexdigest()
        rows.append(Slot("slot-"+key, source, name, title, stamp))
    return sorted(rows, key=lambda s: (-s.stamp, s.name))


class StoryVault(saves.Vault):
    # Preserve the first point and two later ones. One extra recovery point
    # permits rotating even when restoring an older protected snapshot.
    retention = 3
    budget = 3 * saves.LIMIT

    def __init__(self, root):
        self.parent = folder(folder(root/"data")/saves.TITLE)
        self.root = self.parent/"saves"
        self.history = folder(root/"backups")
        require(not self.root.is_symlink() and (self.root.is_dir() or
                ((self.parent/".previous").is_dir() and not (self.parent/".previous").is_symlink())), MISSING)


@dataclass(frozen=True)
class Story:
    key: str
    label: str
    created: int


@dataclass
class Entry:
    record: Story
    rows: list
    backups: list
    issue: str = ""


@dataclass
class Catalog:
    choice: Choice
    main: list
    stories: list
    used: int
    issue: str


class Book:
    def __init__(self, paths):
        self.paths = paths
        self.root = paths.data/"stories"
        self.preference = paths.config/"startup-save.json"
        self.main = saves.Vault(paths)

    def choice(self):
        """An absent file means Latest. A damaged preference needs an explicit new choice."""
        if not self.preference.exists() and not self.preference.is_symlink():
            return Choice()
        try:
            raw = parse_json(read_bytes(self.preference, 2048))
            if isinstance(raw, dict) and raw.get("format") == 1:
                key, source = raw.get("selected"), raw.get("source")
                label = text(raw.get("label"))
                if isinstance(key,str) and isinstance(source,str) and label:
                    if key == source == MAIN:
                        return Choice()
                    if (STORY.fullmatch(key) and key == source) or (
                            PIN.fullmatch(key) and (source == MAIN or STORY.fullmatch(source))):
                        return Choice(key,source,label)
        except (Problem,OSError):
            pass
        return Choice("invalid",MAIN,"Choose a new start")

    def ids(self):
        if not self.root.exists() and not self.root.is_symlink():
            return []
        # Include missing/corrupt marker files in the capacity check. Never
        # delete even a damaged playthrough to make another one fit.
        return sorted(p.name for p in folder(self.root).iterdir() if STORY.fullmatch(p.name))

    def story(self, key):
        require(isinstance(key,str) and STORY.fullmatch(key), MISSING)
        root = folder(folder(self.root)/key)
        data = parse_json(read_bytes(root/"story.json",2048))
        require(isinstance(data,dict) and data.get("key")==key and text(data.get("label")) and
                type(data.get("created")) is int and 0 < data["created"] <= 4102444800, MISSING)
        return Story(key,text(data["label"]),data["created"]), StoryVault(root)

    def catalog(self, main):
        # Read-only, called by the GTK worker. A damaged copy may still have
        # useful recovery points and must not block the other stories.
        chosen = self.choice()
        rows = slots(self.main.root,main) if main else []
        entries = []
        ids = self.ids()
        for key in ids[:MAX_STORIES]:
            try:
                record, vault = self.story(key)
            except (OSError,Problem):
                continue
            entry = Entry(record, [], [])
            try:
                require(vault.root.exists(), "Recovery pending. Continue this story to retry.")
                entry.rows = slots(vault.root,saves.inspect(vault.root,True),key)
            except (OSError,Problem) as exc:
                entry.issue = str(exc)
            try:
                entry.backups = vault.history_list()
            except (OSError,Problem) as exc:
                entry.issue += " Check recovery copies. "+str(exc)
            entries.append(entry)
        entries.sort(key=lambda e:(e.record.key == chosen.source,e.record.created,e.record.key), reverse=True)
        valid = {MAIN, *(s.key for s in rows), *(e.record.key for e in entries),
                 *(s.key for e in entries for s in e.rows)}
        issue = MISSING if chosen.selected not in valid else ""
        if PIN.fullmatch(chosen.selected) and len(ids)>=MAX_STORIES:
            issue = FULL
        return Catalog(chosen,rows,entries,len(ids),issue)

    def _source(self, source):
        return self.main if source == MAIN else self.story(source)[1]

    def _slot(self, key, source):
        vault = self._source(source)
        vault.recover()
        content = saves.inspect(vault.root,True)
        selected = next((s for s in slots(vault.root,content,source) if s.key==key),None)
        require(selected, MISSING)
        return vault, content, selected

    def _create(self, pinned=None):
        require(len(self.ids()) < MAX_STORIES, FULL)
        private(self.root)
        key = "story-"+uuid.uuid4().hex[:12]
        dest = self.root/key
        require(not dest.exists() and not dest.is_symlink(), "Please retry creating this story.")
        label = pinned[2].label if pinned else "New Prologue"
        record = Story(key,text(label),int(time.time()))
        with tempfile.TemporaryDirectory(dir=self.root,prefix=".starting-") as stage:
            tmp = Path(stage)
            data = private(tmp/"data")
            title = private(data/saves.TITLE)
            target = private(title/"saves")
            private(tmp/"backups")
            if pinned:
                vault, content, slot = pinned
                prefixes = tuple(f"{saves.XUID}/{saves.SCID}/{saves.container_name(n)}/"
                                 for n in (slot.name,*EXTRAS))
                files = {n:h for n,h in content.files.items() if n.startswith(prefixes)}
                size = sum(regular(vault.root/n).st_size for n in files)
                require(0 < size <= SEED_LIMIT, "The selected save is too large to copy safely.")
                space(tmp,size)
                copy_files(vault.root,target,files)
                copy = saves.inspect(target)
                require(copy.files == files and [s.key for s in slots(target,copy,slot.source)] == [slot.key],
                        "Could not verify the new playthrough.")
                require(content.key == saves.inspect(vault.root).key, MISSING)
            # Only the selected save and profile containers are copied. Graphics,
            # mods, input and engine options remain launch-time choices.
            write_json(tmp/"story.json",asdict(record))
            for p in (target,title,data,tmp):
                sync_dir(p)
            tmp.rename(dest)
            sync_dir(self.root)
        return record

    def select(self, key, source=MAIN):
        if key == MAIN:
            choice = Choice()
        elif key == "prologue":
            record = self._create()
            choice = Choice(record.key,record.key,record.label)
        elif isinstance(key,str) and STORY.fullmatch(key):
            record, vault = self.story(key)
            vault.recover()
            saves.inspect(vault.root,True)
            choice = Choice(key,key,record.label)
        else:
            require(isinstance(key,str) and PIN.fullmatch(key), MISSING)
            require(len(self.ids()) < MAX_STORIES, FULL)
            slot = self._slot(key,source)[2]
            choice = Choice(key,source,slot.label)
        write_json(self.preference,dict(format=1,**asdict(choice)))
        return choice

    def prepare(self, engine):
        """Return the engine's actual data root. Only a continued vault rotates backups."""
        chosen = self.choice()
        if chosen.selected == MAIN:
            self.main.backup("Before "+engine)
            return self.paths.shared
        if PIN.fullmatch(chosen.selected):
            record = self._create(self._slot(chosen.selected,chosen.source))
            vault = self.story(record.key)[1]
        else:
            record, vault = self.story(chosen.selected)
            # Check ancillary settings and title storage too. A replacement
            # link must never route a story write into the main library.
            vault.recover()
            validate_data(vault.parent.parent)
            vault.backup("Before "+engine)
        return vault.parent.parent

    def restore(self, key, ident):
        return self.story(key)[1].restore(ident)


def validate_data(root):
    stack = [root]
    count = 0
    while stack:
        current = stack.pop()
        for item in current.iterdir():
            count += 1
            require(not item.is_symlink() and count <= 16384 and
                    len(item.relative_to(root).parts) <= 20,
                    "Unexpected or linked files in this story. Check its folder before continuing.")
            if item.is_dir():
                stack.append(item)
            else:
                require(regular(item).st_nlink == 1, "A linked file cannot be used in a separate story.")


def check_prefix(paths, prefix):
    """Proton may populate a prefix even before Play. Exclude both save libraries."""
    prefix = prefix.resolve()
    for base in (paths.shared, paths.data/"stories"):
        location = base.resolve()
        require(not prefix.is_relative_to(location) and not location.is_relative_to(prefix),
                "Choose a Wine or Proton prefix separate from ASTRAL saves and stories.")
