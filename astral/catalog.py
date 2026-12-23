"""User-requested story mods. Only public, pinned downloads, never bundled."""
from __future__ import annotations
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
from functools import lru_cache
import hashlib
import http.client
import subprocess
import tempfile
import time
import io
from pathlib import Path, PurePosixPath
import stat
import tarfile
import tomllib
import zipfile

from . import channel, mod_updates
from .core import (MIB, Problem, atomic, digest, private, read_bytes, regular, require, space)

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


def _folder(paths, engine):
    return private(private(paths.data/"catalog")/engine)


def _receipt(paths, engine, key):
    return _folder(paths, engine)/(offer(engine, key).key+".current")


def active(paths, engine, key):
    base = offer(engine, key)
    try:
        blob = read_bytes(_receipt(paths, engine, key), mod_updates.RECEIPT_LIMIT)
    except FileNotFoundError:
        return base
    return mod_updates.restore(base, engine, blob)


def _archive(paths, engine, item):
    return _folder(paths, engine)/(item.key+"-"+item.version+".archive")


def package(paths, engine, key):
    return _archive(paths, engine, active(paths, engine, key))


def choice(paths, engine, key):
    item = offer(engine, key)
    return private(private(paths.config / "catalog") / engine) / (item.key+".enabled")


def selected(paths, engine, key):
    switch = choice(paths, engine, key)
    try:
        saved = read_bytes(switch, 128)
    except FileNotFoundError:
        return False
    return saved == active(paths, engine, key).sha.encode("ascii")


@lru_cache(maxsize=32)
def _display_check(path, sha, identity):
    # Avoid hashing 80 MB on every GTK redraw. This cache only informs the
    # buttons. Enable and launch always verify a fresh snapshot independently.
    return digest(path, identity[2]) == sha


def installed(paths, engine, key, display=False):
    try:
        item = active(paths, engine, key)
        path = _archive(paths, engine, item)
        st = regular(path, item.size)
        identity = (st.st_dev, st.st_ino, st.st_size, st.st_mtime_ns, st.st_ctime_ns)
        return st.st_size == item.size and (not display or _display_check(path, item.sha, identity))
    except (OSError, Problem):
        return False


def verify(item, data):
    require(len(data) == item.size and hashlib.sha256(data).hexdigest() == item.sha,
            item.title+" changed or did not finish downloading. Download it again before enabling.")


def read_package(paths, engine, key):
    item = active(paths, engine, key)
    require(installed(paths, engine, key), "Download "+item.title+" for this engine or disable it.")
    data = read_bytes(_archive(paths, engine, item), item.size)
    verify(item, data)
    return data


@dataclass(frozen=True)
class Check:
    current: Release
    candidate: Release | None = None
    error: str = ""
    proof: bytes = field(default=b"", repr=False, compare=False)


def compare(current, remote):
    require(current.key == remote.key and channel.version(remote.version) >= channel.version(current.version),
            "The source lists an older version. Keeping your installed copy.")
    if remote.version == current.version:
        require((current.size, current.sha) == (remote.size, remote.sha),
                "The release changed without a version increase. Keeping your installed copy.")
        return Check(current)
    require(remote.sha != current.sha, "The release has the same file as your installed copy.")
    return Check(current, remote)


def scan(paths, get=None):
    """Only query the fixed catalog for installed, verified packages. Never import user mods."""
    if not (paths.data/"catalog").exists():
        return {}
    pending, results = {}, {}
    with ThreadPoolExecutor(3) as pool:
        for (engine, key), base in OFFERS.items():
            try:
                item = active(paths, engine, key)
                if installed(paths, engine, key, display=True):
                    pending[engine,key] = (item, pool.submit(mod_updates.latest, base, engine, get or channel.fetch))
                elif _archive(paths, engine, item).exists():
                    results[engine,key] = Check(item, error="Check the download in Mods before updating.")
            except (OSError, Problem):
                results[engine,key] = Check(base, error="Could not read this installation. Check Mods.")
        for pair, (item, task) in pending.items():
            try:
                remote, proof = task.result()
                result = compare(item, remote)
                results[pair] = Check(item, remote, proof=proof) if result.candidate else result
            except Problem as exc:
                results[pair] = Check(item, error=str(exc))
            except Exception:
                results[pair] = Check(item, error="Couldn’t reach the publisher. Try Check now again later.")
    return results


def _pending(paths, pair):
    return paths.state/("pending-"+pair[0]+"-"+pair[1]+".json")


def remember(paths, checks):
    """Cache small notices only. They never authorize an install."""
    for pair in OFFERS:
        check = checks.get(pair)
        path = _pending(paths, pair)
        if check and check.candidate and check.proof:
            atomic(path, check.proof)
        else:
            path.unlink(missing_ok=True)


def pending(paths):
    results = {}
    for pair, base in OFFERS.items():
        try:
            proof = read_bytes(_pending(paths, pair), mod_updates.RECEIPT_LIMIT)
            if not installed(paths, *pair):
                continue
            item = active(paths, *pair)
            remote = mod_updates.restore(base, pair[0], proof)
            if compare(item, remote).candidate:
                results[pair] = Check(item, remote, proof=proof)
        except (OSError, Problem, subprocess.SubprocessError):
            continue
    return results


def formatted_size(size):
    return f"{size/MIB:.1f} MiB" if size >= MIB else f"{size/1024:.0f} KiB"


class Progress(str):
    """A normal text status for CLI callbacks, with numeric progress for GTK."""
    def __new__(cls, item, count, verifying=False):
        fraction = count / item.size
        unit = MIB if item.size >= MIB else 1024
        received = f"{count/unit:.1f}" if unit == MIB else f"{count/unit:.0f}"
        status = ("Verifying " if verifying else "Downloading ")+item.title
        obj = str.__new__(cls, f"{status} · {count*100//item.size}% · {received} / {formatted_size(item.size)}")
        obj.fraction = fraction
        return obj


def _receive(paths, engine, item, report, get, receipt=None):
    path = _archive(paths, engine, item)
    space(path.parent, item.size + item.unpacked)
    out = io.BytesIO()

    class Sink:
        last = 0
        def write(self, block):
            require(out.tell()+len(block) <= item.size, "Mod download exceeded its approved size.")
            written = out.write(block)
            now = time.monotonic()
            if report and (now-self.last >= .10 or out.tell() == item.size):
                self.last = now
                report(Progress(item, out.tell()))
            return written

    if report:
        report(Progress(item, 0))
    try:
        get(item.url, item.size, Sink(), None)
    except (OSError, http.client.HTTPException) as exc:
        raise Problem(f"{item.title} download interrupted. Try again later. Your files are unchanged.") from exc
    data = out.getvalue()
    require(len(data) == item.size, item.title+" download incomplete. Please try again.")
    if report:
        report(Progress(item, item.size, True))
    verify(item, data)
    if receipt is not None:
        # Never select a changed native package until its complete layout and
        # metadata have passed in an empty, private directory. No code runs.
        with tempfile.TemporaryDirectory(dir=path.parent, prefix=".validate-") as folder:
            _extract(engine, item, data, Path(folder))
        require(mod_updates.restore(offer(engine, item.key), engine, receipt) == item, mod_updates.BAD)
        require(compare(active(paths, engine, item.key), item).candidate == item,
                "The installed version changed. Check again.")
    atomic(path, data)
    if receipt is not None:
        # The versioned old archive is retained. The new hash has never been enabled.
        atomic(_receipt(paths, engine, item.key), receipt)
    return item.title+" "+item.version+" verified. "+("Enabled for your next launch."
               if selected(paths, engine, item.key) else "Choose Enable in Mods to use it.")


def download(paths, engine, key, report=None, get=None):
    return _receive(paths, engine, active(paths, engine, key), report, get or channel.fetch)


def update(paths, engine, key, approved, report=None, get=None):
    """The caller supplies an offer from scan(), never a download URL to trust."""
    current = active(paths, engine, key)
    require(isinstance(approved, Check) and approved.current == current and approved.candidate
            and installed(paths, engine, key, display=True), "Check for updates again before downloading.")
    if report:
        report("Rechecking "+current.title+" with the publisher…")
    get = get or channel.fetch
    remote, receipt = mod_updates.latest(offer(engine, key), engine, get)
    require(compare(current, remote) == approved, "The publisher changed the offer. Check again before downloading.")
    return _receive(paths, engine, remote, report, get, receipt)


def enable(paths, engine, key, on):
    item = active(paths, engine, key) if on else offer(engine, key)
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


def _extract(engine, item, contents, dest):
    key = item.key
    data = io.BytesIO(contents)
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
    if item.version == offer(engine, key).version:
        require(len(names) == item.count and total == item.unpacked, "Incomplete mod package.")
    folder = dest/key if engine == "pengvin" else dest
    native = folder/item.library
    require(native.is_file(), "Missing native mod library.")
    with native.open("rb") as lib:
        header = lib.read(64)
        if engine == "pengvin":
            require(len(header) == 64 and header[:6] == b"\x7fELF\x02\x01"
                    and header[16:20] == b"\x03\x00\x3e\x00", "Expected an x86-64 Linux mod.")
        else:
            require(len(header) == 64 and header[:2] == b"MZ", "Expected a Windows DLL for Proton.")
            lib.seek(int.from_bytes(header[60:64], "little"))
            require(lib.read(6) == b"PE\x00\x00\x64\x86", "Expected a 64-bit mod for Proton.")
    if key == "homestead":
        require((folder/"Homestead"/"MANIFEST.txt").is_file() and (folder/"Homestead"/"listings.tsv").is_file(),
                "Missing Homestead data files.")
    if engine == "pengvin":
        meta = tomllib.loads(read_bytes(dest/key/"mod.toml", 64*1024).decode())
        require(meta.get("name") == item.title and meta.get("version") == item.version
                and meta.get("library") == item.library and not meta.get("network")
                and meta.get("abi", "1.0") in ("1.0", "1.2"), "Unexpected PengVIn mod version.")


def stage(paths, engine, key, dest):
    item = active(paths, engine, key)
    _extract(engine, item, read_package(paths, engine, key), dest)
    if engine == "pengvin":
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
