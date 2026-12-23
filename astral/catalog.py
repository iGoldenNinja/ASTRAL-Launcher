"""User-requested story mods. Only public, pinned downloads, never bundled."""
from __future__ import annotations
from dataclasses import dataclass
from functools import lru_cache
import hashlib
import io
from pathlib import Path, PurePosixPath
import stat
import tarfile
import tomllib
import zipfile

from . import channel
from .core import (MIB, Problem, atomic, private, read_bytes, regular, require, space)

HOMESTEAD = "https://git.gtahub.st/seven/homestead"
WEATHER = "https://github.com/mirrox1337/random-weather"


@dataclass(frozen=True)
class Release:
    key: str
    title: str
    version: str
    page: str
    url: str
    size: int
    sha: str
    count: int
    unpacked: int
    library: str


# These are publisher links, not paths read from the UI or an update manifest.
OFFERS = {
    ("vodka", "homestead"): Release(
        "homestead", "Homestead", "0.3.0", HOMESTEAD,
        "https://git.gtahub.st/attachments/324d12f6-560e-442f-8234-186a80869e43",
        80059869, "08a3ebc6af29665ce96ddb589edecca7ee5920f26d59d7dc57b29962b96c76b1",
        3411, 79531533, "homestead.dll"),
    ("pengvin", "homestead"): Release(
        "homestead", "Homestead", "0.3.0", HOMESTEAD,
        "https://git.gtahub.st/attachments/5ee5c065-e9dc-4a67-96bd-b3a4b8054e0d",
        80393254, "7098be4c8d49bb17abdace4b95c5d8985383ddb078627351c163883110fbc74f",
        3412, 79796582, "libhomestead.so"),
    ("pengvin", "random-weather"): Release(
        "random-weather", "Random Weather", "1.4.1", WEATHER,
        WEATHER + "/releases/download/v1.4.1/random-weather-1.4.1.tar.gz",
        229422, "1a3daf9fb557830b51b41c86653f2cd19e8aa4f08fc737b7529f0a5f0b84b86f",
        6, 552576, "librandom_weather.so"),
}


def offer(engine, key):
    require((engine, key) in OFFERS, "This mod is unavailable for the selected engine.")
    return OFFERS[engine, key]


def available(engine):
    return [item for (target, _), item in OFFERS.items() if target == engine]


def package(paths, engine, key):
    item = offer(engine, key)
    return private(private(paths.data / "catalog") / engine) / (key+"-"+item.version+".archive")


def choice(paths, engine, key):
    item = offer(engine, key)
    return private(private(paths.config / "catalog") / engine) / (item.key+".enabled")


def selected(paths, engine, key):
    item = offer(engine, key)
    switch = choice(paths, engine, key)
    try:
        return read_bytes(switch, 128) == item.sha.encode("ascii")
    except FileNotFoundError:
        return False


@lru_cache(maxsize=32)
def _display_check(path, sha, identity):
    # Avoid hashing 80 MB on every GTK redraw. This cache only informs the
    # buttons. Enable and launch always verify a fresh snapshot independently.
    return hashlib.sha256(read_bytes(path, identity[2])).hexdigest() == sha


def installed(paths, engine, key, display=False):
    item = offer(engine, key)
    try:
        path = package(paths, engine, key)
        st = regular(path, item.size)
        identity = (st.st_dev, st.st_ino, st.st_size, st.st_mtime_ns, st.st_ctime_ns)
        return st.st_size == item.size and (not display or _display_check(path, item.sha, identity))
    except (OSError, Problem):
        return False


def verify(item, data):
    require(len(data) == item.size and hashlib.sha256(data).hexdigest() == item.sha,
            item.title+" changed or did not finish downloading. Download it again before enabling.")


def read_package(paths, engine, key):
    item = offer(engine, key)
    require(installed(paths, engine, key), "Download "+item.title+" for this engine or disable it.")
    data = read_bytes(package(paths, engine, key), item.size)
    verify(item, data)
    return data


def download(paths, engine, key, report=None, get=channel.fetch):
    item = offer(engine, key)
    path = package(paths, engine, key)
    space(path.parent, item.size)
    out = io.BytesIO()
    def update(text):
        if report:
            report("Downloading "+item.title+" · "+text.rsplit(" · ", 1)[-1])
    get(item.url, item.size, out, update)
    data = out.getvalue()
    verify(item, data)
    atomic(path, data)
    return item.title+" verified. "+("Enabled for your next launch." if selected(paths, engine, key)
                                     else "Choose Enable to use it.")


def enable(paths, engine, key, on):
    item = offer(engine, key)
    require(type(on) is bool, "Select Enable or Disable.")
    switch = choice(paths, engine, key)
    if on:
        from .mods import policy
        policy(engine)
        read_package(paths, engine, key)
        atomic(switch, item.sha.encode("ascii"))
    else:
        switch.unlink(missing_ok=True)
    return item.title+(" enabled for the next launch." if on else " disabled. Your records are unchanged.")


def safe_name(engine, item, name):
    require(name.isascii() and len(name) <= 160 and "\\" not in name and ":" not in name
            and all(c >= " " for c in name)
            and all(p not in ("", ".", "..") and not p.endswith((" ", ".")) for p in name.split("/")),
            "Invalid mod archive path.")
    path = PurePosixPath(name)
    prefix = item.key + "/" if engine == "pengvin" else ""
    permitted = {prefix + item.library}
    if engine == "pengvin":
        permitted.add(prefix + "mod.toml")
    if item.key == "random-weather":
        permitted.update(prefix + x for x in ("README.md", "LICENSE", "GPL-3.0.txt", "LICENSE-BINARY.txt"))
    require(name in permitted or (item.key == "homestead" and name.startswith(prefix+"Homestead/")
            and path.suffix in (".jpg", ".png", ".md", ".txt", ".tsv")), "Unexpected file in mod archive.")
    return path


def stage(paths, engine, key, dest):
    item = offer(engine, key)
    data = io.BytesIO(read_package(paths, engine, key))
    space(dest, item.unpacked)
    names = set()
    total = 0

    def extract(name, length, stream):
        nonlocal total
        path = dest / safe_name(engine, item, name)
        total += length
        require(0 <= length <= 32*MIB and total <= item.unpacked and len(names) < item.count
                and name.casefold() not in names, "Invalid mod package size or duplicate name.")
        names.add(name.casefold())
        path.parent.mkdir(parents=True, mode=0o700, exist_ok=True)
        with stream, path.open("xb") as out:
            block = stream.read(length + 1)
            require(len(block) == length, "Incomplete mod file.")
            out.write(block)

    if key == "homestead":
        with zipfile.ZipFile(data) as archive:
            for entry in archive.infolist():
                require(stat.S_IFMT(entry.external_attr >> 16) in (0, stat.S_IFREG)
                        and not entry.is_dir() and not entry.flag_bits & 1, "Unexpected Homestead file type.")
                extract(entry.filename, entry.file_size, archive.open(entry))
    else:
        with tarfile.open(fileobj=data, mode="r:gz") as archive:
            for entry in archive:
                require(entry.isreg() and not entry.sparse, "Unexpected Random Weather file type.")
                extract(entry.name, entry.size, archive.extractfile(entry))
    require(len(names) == item.count and total == item.unpacked, "Incomplete mod package.")
    if engine == "pengvin":
        meta = tomllib.loads(read_bytes(dest/key/"mod.toml", 64*1024).decode())
        require(meta.get("name") == item.title and meta.get("version") == item.version
                and meta.get("library") == item.library and not meta.get("network")
                and meta.get("abi", "1.0") in ("1.0", "1.2"), "Unexpected PengVIn mod version.")
        # The host uses the folder ID for data, independent of the display name.
        # Keep per-mod records outside the throwaway native code directory, even
        # on an interrupted session. Only the launcher creates this link.
        records = private(private(paths.data/"mod-records")/key)
        private(dest/".pengvin"/"data")
        (dest/".pengvin"/"data"/key).symlink_to(records, target_is_directory=True)
    return item.key


def keep_log(paths, engine, dest):
    folder = dest/"homestead" if engine == "pengvin" else dest
    log = folder/"Homestead"/"homestead.log"
    if folder.is_symlink() or log.parent.is_symlink() or not log.exists():
        return
    try:
        atomic(paths.state/("homestead-"+engine+".log"), read_bytes(log, 4*MIB))
    except (OSError, Problem):
        pass  # Optional diagnostic only, never interfere with save recovery.
