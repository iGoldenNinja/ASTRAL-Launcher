"""Owner-local paths, atomic settings and file operations."""
from __future__ import annotations

import contextlib
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
import tempfile
from dataclasses import dataclass

from . import ENGINES

ROOT = Path(__file__).resolve().parents[1]
MIB = 1024 * 1024
GAME_EXE = "game_scarlett_master.exe"
PG_LIBS = ("msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll", "libHttpClient.GDK.dll", "Bink2Scarlett.dll")
TITLE_SHA = "e95020b2fa4a721db3df59fdecf75621730ac559d8835252f6c3b658d5a08993"
RESOLUTIONS = ("auto", "1280x720", "1920x1080", "2560x1440", "3840x2160")
CHOICES = {
    "engine": tuple(ENGINES), "theme": ("night", "day"),
    "resolution": RESOLUTIONS, "fps": ("default", "30", "40", "60", "120"),
    "runner": ("managed", "proton", "wine"), "preparation": ("balanced", "fast", "full"),
    "precompile": ("smart", "first", "all", "off"),
    "vodka_scale": ("default", "fsr", "dlss", "xess"),
    "pengvin_scale": ("title", "off", "fsr3", "fsr4"),
    "quality": ("quality", "balanced", "performance"),
}
PATH_KEYS = ("game", "proton", "prefix", "proton_prefix", "wine", "graphics")
BOOL_KEYS = ("fullscreen", "vsync", "hud", "trainer", "hint_seen", "auto_checks", "updates_asked")
DEFAULTS = {**{key: vals[0] for key, vals in CHOICES.items()},
            **dict.fromkeys(PATH_KEYS, ""), **dict.fromkeys(BOOL_KEYS, False),
            "workers": 0, "format": 1}


class Problem(Exception):
    """A recoverable problem with a message safe to present as plain text."""


def require(condition, message):
    if not condition:
        raise Problem(message)


def output_path(p):
    require(p.is_absolute() and ".." not in p.parts and not any(
        ord(c) < 32 or c in ":\\" for c in str(p)), f"Choose an absolute Linux path without colons or backslashes for {p.name}.")
    return p


def private(p):
    p = output_path(Path(p))
    require(not p.is_symlink(), f"Choose a real folder for {p.name}.")
    p.mkdir(mode=0o700, parents=True, exist_ok=True)
    info = p.lstat()
    require(stat.S_ISDIR(info.st_mode) and info.st_uid == os.getuid()
            and not (info.st_mode & 0o022), f"{p} needs to be owned and writable only by you.")
    return p


def regular(p, limit=None):
    s = p.lstat()
    require(stat.S_ISREG(s.st_mode) and (limit is None or s.st_size <= limit),
            f"Unexpected file or size at {p.name}. Choose a regular file.")
    return s


def read_bytes(p, cap=MIB):
    regular(p, cap)
    with p.open("rb") as f:
        b = f.read(cap + 1)
    require(len(b) <= cap, f"{p.name} is too large.")
    return b


def digest(p, cap=1024*MIB):
    regular(p, cap)
    with p.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def parse_json(blob):
    def pairs(items):
        result = dict(items)
        require(len(result) == len(items), "Repeated fields in JSON.")
        return result
    try:
        return json.loads(blob, object_pairs_hook=pairs, parse_constant=lambda x: int(x))
    except (ValueError, TypeError, UnicodeError, RecursionError) as e:
        raise Problem("Unreadable JSON. The original file has been kept.") from e


def sync_dir(p):
    fd = os.open(p, os.O_DIRECTORY | os.O_RDONLY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def atomic(p, data, mode=0o600):
    private(p.parent)
    require(not p.is_symlink(), f"Cannot replace the link {p.name}.")
    fd, name = tempfile.mkstemp(prefix=".writing-", dir=p.parent)
    try:
        with os.fdopen(fd, "wb") as out:
            os.fchmod(out.fileno(), mode)
            out.write(data)
            out.flush()
            os.fsync(out.fileno())
        os.replace(name, p)
        sync_dir(p.parent)
    finally:
        Path(name).unlink(missing_ok=True)


def write_json(p, data):
    atomic(p, (json.dumps(data, sort_keys=True, ensure_ascii=False, indent=2, allow_nan=False)+"\n").encode())


def space(p, needed):
    require(shutil.disk_usage(p).free >= needed + 128*MIB,
            f"Free at least {needed // MIB + 129} MiB in {p} before continuing.")


def relative_name(name):
    require(isinstance(name, str) and 0 < len(name) <= 600 and
            all(part not in ("", ".", "..") and len(part.encode()) <= 240 for part in name.split("/"))
            and not any(ord(c) < 32 or c in ":\\" for c in name), "Unexpected file path.")
    return name


def inventory(root, max_bytes=512*MIB, max_files=4096):
    """List regular files without following links. Reject all special entries."""
    require(root.is_dir() and not root.is_symlink(), f"Choose a regular folder for {root.name}.")
    files, seen, count, total = {}, set(), 0, 0
    def walk(folder):
        nonlocal count, total
        for path in folder.iterdir():
            rel = relative_name(path.relative_to(root).as_posix())
            count += 1
            require(count <= max_files and rel.count("/") <= 14 and rel.casefold() not in seen,
                    f"Too many files, excessive nesting or conflicting names in {root.name}.")
            seen.add(rel.casefold())
            if stat.S_ISDIR(path.lstat().st_mode):
                walk(path)
            else:
                total += regular(path).st_size
                require(total <= max_bytes, f"{root.name} exceeds {max_bytes // MIB} MiB.")
                files[rel] = digest(path, max_bytes)
    walk(root)
    return files


def copy_files(src, dest, files, mode=0o600):
    """Copy a previously inventoried set to a new tree and verify its bytes."""
    private(dest)
    parents = {dest}
    for name, sha in files.items():
        src_file = src / relative_name(name)
        target = dest / name
        regular(src_file)
        private(target.parent)
        with src_file.open("rb") as stream, target.open("xb") as out:
            os.fchmod(out.fileno(), mode)
            shutil.copyfileobj(stream, out, 1024 * 512)
        require(digest(target) == sha, f"{name} changed during copying.")
        folder = target.parent
        while folder != dest:
            parents.add(folder)
            folder = folder.parent
    # Finish writes first so journalled filesystems can batch commits without giving up durability.
    for name in files:
        with (dest / name).open("rb") as src:
            os.fsync(src.fileno())
    for p in sorted(parents, key=lambda a: len(a.parts), reverse=True):
        sync_dir(p)


def cpus():
    return sorted(os.sched_getaffinity(0)) or [0]


@dataclass(frozen=True)
class Paths:
    config: Path
    data: Path
    cache: Path
    state: Path

    @classmethod
    def current(cls):
        def xdg(key, fallback):
            value = Path(os.environ.get("XDG_"+key+"_HOME", ""))
            return (value if value.is_absolute() else Path.home() / fallback) / "astral-linux"
        return cls(xdg("CONFIG", ".config"), xdg("DATA", ".local/share"),
                   xdg("CACHE", ".cache"), xdg("STATE", ".local/state"))

    @property
    def shared(self):
        return self.data / "shared"

    @property
    def backups(self):
        return self.data / "recovery"

    @property
    def prefs(self):
        return self.config / "settings.json"

    @property
    def deps(self):
        return self.data / "pengvin" / "deps"

    @property
    def radv(self):
        return self.deps / "mesa-inst/share/vulkan/icd.d/radeon_icd.x86_64.json"

    def init(self):
        for p in (self.config, self.data, self.cache, self.state, self.backups):
            private(p)
        return self

    @contextlib.contextmanager
    def exclusive(self):
        self.init()
        fd = os.open(self.state / "launcher.lock", os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o600)
        try:
            try:
                fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError as e:
                raise Problem("ASTRAL or a game is already running. Close it before changing this library.") from e
            # A launched child inherits the same file description until it exits.
            yield fd
        finally:
            os.close(fd)


def checked(values):
    require(isinstance(values, dict) and values.get("format") == 1 and not values.keys()-DEFAULTS.keys(),
            "Settings belong to a different launcher version. Your file has been kept.")
    result = {**DEFAULTS, **values}
    for key in DEFAULTS:
        v = result[key]
        require(type(v) is type(DEFAULTS[key]), f"Invalid setting for {key}.")
        if key in CHOICES:
            require(v in CHOICES[key], f"Invalid choice for {key}.")
        if key in PATH_KEYS and v:
            output_path(Path(v))
    require(0 <= result["workers"] <= 8192, "Invalid shader CPU limit.")
    return result


def load(paths):
    if paths.prefs.is_symlink() or paths.prefs.exists():
        return checked(parse_json(read_bytes(paths.prefs, 64*1024)))
    return DEFAULTS.copy()


def save(paths, values):
    write_json(paths.prefs, checked(values))


def game_folder(selected, engine):
    require(engine in ENGINES, "Select a supported engine.")
    require(selected, "Choose the folder with game_scarlett_master.exe and the RPF files together.")
    p = output_path(Path(selected))
    if p.name == GAME_EXE and p.is_file():
        p = p.parent
    if not (p/GAME_EXE).is_file() and (p/"game"/GAME_EXE).is_file():
        p = p / "game"
    p = output_path(p.resolve())
    required = "appdata0.rpf" if engine == "vodka" else "shaders.rpf"
    for name in (GAME_EXE, required):
        f = p / name
        require(f.is_file() and not f.is_symlink() and f.stat().st_size > 0 and os.access(f, os.R_OK),
                f"Missing or unreadable {name}. Put {GAME_EXE} beside the RPF files and check capitalization.")
    if engine == "pengvin":
        present = {f.name.lower() for f in p.iterdir() if f.is_file() and not f.is_symlink() and f.stat().st_size}
        missing = [name for name in PG_LIBS if name.lower() not in present]
        require(not missing, "Restore these files from your own game folder beside "+GAME_EXE+" — "+", ".join(missing)+".")
    return p
