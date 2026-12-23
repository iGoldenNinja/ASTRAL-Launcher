"""Find existing VODKA / LARP progress. Only explicit imports use the vault."""
from collections import deque
from dataclasses import dataclass
from itertools import islice
import os
from pathlib import Path
import re
import stat

from . import core, saves, stories


@dataclass(frozen=True)
class Source:
    root: Path
    label: str
    count: int
    newest: int


# Don't spin up automounts or query remote filesystems to look for game saves.
_LOCAL = {"ext2", "ext3", "ext4", "xfs", "btrfs", "f2fs", "bcachefs", "zfs",
          "vfat", "exfat", "ntfs", "ntfs3", "tmpfs", "overlay", "drvfs"}


def mounts():
    table = {}
    try:
        with open("/proc/self/mountinfo", encoding="utf-8", errors="surrogateescape") as stream:
            for line in stream:
                left, sep, right = line.partition(" - ")
                if sep and len(left.split()) >= 5 and right.split():
                    path = re.sub(r"\\([0-7]{3})", lambda m: chr(int(m[1], 8)), left.split()[4])
                    device = right.split()
                    table[Path(path)] = device[0] in _LOCAL or (
                        device[0] == "fuseblk" and len(device) > 1 and device[1].startswith("/dev/"))
    except OSError:
        return {}
    return table


def local(path, table):
    if not path.is_absolute() or ".." in path.parts or not table.get(Path("/")):
        return False
    try:
        for p in (*reversed(path.parents), path):
            if not table.get(p, True) or not stat.S_ISDIR(p.lstat().st_mode):
                return False
        return True
    except (OSError, ValueError):
        return False


def _folders(path, size):
    with os.scandir(path) as entries:
        items = list(islice(entries, size + 1))
    core.require(len(items) <= size and all(e.is_dir(follow_symlinks=False) for e in items),
                 "Expected ordinary save folders.")
    return [Path(e.path) for e in items]


def preview(root, table):
    """Read small manifests and slot headers only. Verify all bytes at import."""
    if not local(root, table):
        return 0, 0
    account = root / saves.XUID
    provider = account / saves.SCID
    if (not table.get(account, True) or not table.get(provider, True)
            or _folders(root, 1) != [account] or _folders(account, 1) != [provider]):
        return 0, 0
    count = newest = 0
    budget = 8192
    for container in _folders(provider, 256):
        if not table.get(container, True):
            return 0, 0
        current = None
        for version in _folders(container, 256):
            if not re.fullmatch(r"v[1-9][0-9]{0,19}", version.name):
                return 0, 0
            number = int(version.name[1:])
            if number >= 2**64 or not table.get(version, True):
                return 0, 0
            with os.scandir(version) as files:
                for file in files:
                    budget -= 1
                    if (budget < 0 or not table.get(Path(file.path), True)
                            or not file.is_file(follow_symlinks=False)):
                        return 0, 0
            name, display, n = saves.manifest(version)
            if current is None or number > current[0]:
                current = (number, name, display, n, version)
        if current and current[3] and stories.SARC.fullmatch(current[1]):
            version = current[4]
            if core.regular(version / "0").st_size:
                count += 1
                newest = max(newest, stories.presentation(version, current[2])[1])
    return count, newest


def _brand(name):
    if any(tag in name for tag in ("vodka", "viztay", "skuza")):
        return "VODKA"
    if "larp" in name:
        return "LARP"
    if any(tag in name for tag in ("gta", "americas", "grand theft auto")):
        return "VODKA / LARP"
    return ""


def _roots(paths, cfg, table):
    home = Path.home()
    for parent in (home, paths.cache.parent, paths.data.parent, paths.config.parent,
                   home / ".cache", home / ".local/share", home / ".config"):
        yield parent
    for p, ok in table.items():
        if ok and len(p.parts) > 2 and (
                p.parts[1] in {"mnt", "media"} or p.parts[1:3] == ("run", "media")):
            yield p
    if cfg.get("game"):
        game = Path(cfg["game"])
        yield game
        if game.parent != Path("/"):
            yield game.parent
    user = home.name
    prefixes = [home / ".wine", paths.data / "prefixes" / "managed"]
    prefixes += [Path(s) for s in (cfg.get("prefix"), cfg.get("proton_prefix"),
                                  os.getenv("WINEPREFIX")) if s]
    for prefix in prefixes:
        for sub in ("drive_c/users", "pfx/drive_c/users"):
            for name in {user, "steamuser"}:
                for appdata in ("AppData/Local", "AppData/Roaming"):
                    yield prefix / sub / name / appdata


def find(paths, cfg, *, table=None, folders=None):
    table = mounts() if table is None else table
    here = paths.shared / saves.TITLE / "saves"
    sources, visited = {}, set()
    if local(here, table):
        st = here.stat()
        visited.add((st.st_dev, st.st_ino))

    def add(data, label):
        root = data / saves.TITLE / "saves"
        try:
            if (not local(root, table) or any(not c.isprintable() for c in str(root))
                    or len(sources) >= 128):
                return
            st = root.stat()
            key = st.st_dev, st.st_ino
            if key in visited:
                return
            visited.add(key)
            count, newest = preview(root, table)
            if count:
                sources[root] = Source(root, label or "VODKA / LARP", count, newest)
        except (core.Problem, OSError, ValueError, OverflowError):
            pass

    if folders is None:
        folders = _roots(paths, cfg, table)
        for label in ("VODKA", "LARP"):
            direct = os.getenv(label + "_DATA_DIR")
            if direct:
                add(Path(direct), label)
    seen = set()
    for folder in folders:
        if folder in seen or not local(folder, table):
            continue
        queue = deque([(folder, _brand(folder.name.casefold()), 0)])
        left, remaining = 256, 32768
        while left and remaining and queue:
            current, label, depth = queue.popleft()
            if current in seen:
                continue
            seen.add(current)
            left -= 1
            try:
                with os.scandir(current) as entries:
                    for ent in islice(entries, min(remaining, 4096)):
                        remaining -= 1
                        name = ent.name.casefold()
                        if (name.startswith((".", "$", "astral")) or
                                any(x in name for x in ("backup", "archive", "scratch")) or
                                name in {"cache", "mods", "webview", "logs", "recovery", "shaders",
                                         "src", "target", "node_modules", "tmp", "users", "review",
                                         "tests", "benchmarks", "fixtures"}):
                            continue
                        child = Path(ent.path)
                        if not table.get(child, True) or not ent.is_dir(follow_symlinks=False):
                            continue
                        if name in {"data", "playerdata", "player data", "player-data"}:
                            add(child, label)
                        elif name == saves.TITLE.casefold():
                            add(current, label)
                        elif depth < 6 and len(queue) < left and (
                                _brand(name) or (label and depth < 5) or name in
                                {"games", "documents", "downloads", "desktop", "launchers", "app",
                                 "steam", "steamlibrary", "steamapps", "common", "portable", "apps",
                                 "saved games", "my games", "juegos", "jeux", "spiele", "игры", "游戏"}):
                            queue.append((child, _brand(name) or label, depth + 1))
            except (OSError, ValueError):
                continue
    return sorted(sources.values(), key=lambda s: (-s.newest, str(s.root)))


def check(source):
    """Refuse a vanished or changed source after a user has reviewed it."""
    core.require(preview(source.root, mounts()) == (source.count, source.newest),
                 "The save folder changed. Refresh Saves and select it again.")
