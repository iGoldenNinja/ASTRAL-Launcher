"""Package an offline Windows kit from committed sources and two explicit PE inputs.

Run in a clean Git clone. No network, installation, signing or deployment.
Python 3.11+ and git are required. The destination must be empty.
"""
from __future__ import annotations

import argparse
import hashlib
import io
import json
import re
from pathlib import Path, PurePosixPath
import struct
import subprocess
import tarfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
BASE = "06f2e4dbbc426c2723153a84f2c086bb83669d4aa6a4aef00dcc40b531a59b8f"
VERSION = json.loads((ROOT / "launcher/source/package.json").read_bytes())["version"]
if not re.fullmatch(r"(?:0|[1-9]\d{0,4})(?:\.(?:0|[1-9]\d{0,4})){2}", VERSION, re.ASCII):
    raise ValueError("Invalid release version")
MAJOR, MINOR, PATCH = map(int, VERSION.split("."))
if max(MAJOR, MINOR, PATCH) > 65535:
    raise ValueError("Windows version field out of range")
NAME = "ASTRAL-" + VERSION
STAMP = (2026, 12, 13, 0, 0, 0)


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def git(*args: str) -> bytes:
    return subprocess.check_output(["git", "-C", str(ROOT), *args])


def require(ok, message: str):
    if not ok:
        raise ValueError(message)


def manifest(data):
    return "".join(f"{digest(data[k])}  {k}\n" for k in sorted(data)).encode("utf-8")


def write_archive(path: Path, files: dict[str, bytes]):
    require(len(files) == len(set(k.casefold() for k in files)), "Duplicate names")
    require("CONTENTS.sha256" not in files, "Stale checksums")
    entries = dict(files)
    entries["CONTENTS.sha256"] = manifest(files)
    with zipfile.ZipFile(path, "x", zipfile.ZIP_DEFLATED) as z:
        for name in sorted(entries):
            entry = zipfile.ZipInfo(name, STAMP)
            entry.create_system = 3
            entry.external_attr = 0o100644 << 16
            z.writestr(entry, entries[name], compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
    with zipfile.ZipFile(path) as z:
        require(z.namelist() == sorted(entries), "Incomplete archive")
        for name in sorted(entries):
            require(z.read(name) == entries[name], f"Archive verification failed for {name}")


def source_files(revision):
    files = {}
    with tarfile.open(fileobj=io.BytesIO(git("archive", "--format=tar", revision))) as t:
        for member in t:
            if member.isdir():
                continue
            name = member.name
            key = PurePosixPath(name)
            require(member.isfile() and not key.is_absolute() and ".." not in key.parts, name)
            require(key.suffix.lower() not in {".exe", ".dll", ".log", ".pdb", ".zip", ".pem", ".key"}, name)
            require(not {".env", "node_modules", ".git", "launcher-config.json", "builds.json"}.intersection(key.parts), name)
            files[name] = t.extractfile(member).read()
    return files


def package(reference: Path, engine: Path, launcher: Path, output: Path, public_ready=False):
    require(not git("status", "--porcelain", "--untracked-files=all"), "Commit or clean local edits first")
    revision = git("rev-parse", "HEAD").decode().strip()
    sources = source_files(revision)
    require(json.loads(sources["launcher/source/package.json"])["version"] == VERSION, "Version mismatch")
    shaders = sources["SHADERS.txt"].decode().splitlines()
    require(len(shaders) == len(set(shaders)) == 164, "Unexpected shader set")
    require(all(re.fullmatch(r"(?:nvidia-od/)?[\w.-]+\.(?:dxil|interface|views)", n) for n in shaders),
            "Unexpected shader name")
    static = ["app/ASTRAL-Horizon.ico", "app/Archivo-OFL.txt", "app/Inter-OFL.txt",
              "app/LICENSE.txt", "runtime/LICENSE.txt", "runtime/licenses/D3D12MA-LICENSE.txt",
              "runtime/licenses/D3D12MA-NOTICES.txt", "runtime/licenses/VI-Ultrawide-CREDITS.txt"]
    static += ["runtime/shader-replace/" + n for n in shaders]
    original = reference.read_bytes()
    require(digest(original) == BASE, "Wrong 1.1.2 reference archive")
    with zipfile.ZipFile(io.BytesIO(original)) as z:
        windows = {name: z.read(name) for name in static}
    for name in ("LICENSE", "CREDITS.md", "SETUP.txt", "VERIFICATION.txt", "THIRD-PARTY-NOTICES.txt",
                 "licenses/LarpCity-1.3.1/CREDITS.md", "licenses/LarpCity-1.3.1/LICENSE"):
        windows[name] = sources[name]
    windows["app/portable-start"] = b"astral-portable-v2"
    windows["runtime/vodka.exe"] = engine.read_bytes()
    windows["app/ASTRAL.exe"] = launcher.read_bytes()
    for key in ("runtime/vodka.exe", "app/ASTRAL.exe"):
        require(windows[key].startswith(b"MZ"), f"Missing PE input for {key}")
    # Sanity checks for accidental use of an old build. These byte markers
    # do not authenticate an input. The reviewer must check the actual PEs.
    require(f"VODKA-BUILD-ID:{NAME};".encode() in windows["runtime/vodka.exe"], "Wrong engine stamp")
    fields = (MAJOR << 16 | MINOR, PATCH << 16)
    fixed_info = struct.pack("<6I", 0xFEEF04BD, 0x10000, *fields, *fields)
    require(windows["app/ASTRAL.exe"].count(fixed_info) == 1, "Wrong launcher file or product version")
    if public_ready:
        for name in ("SETUP.txt", "VERIFICATION.txt", "README.md", "BUILD.md"):
            require(not re.search(rb"private review|private candidate|release on hold|do not publish",
                                  sources[name], re.I), f"Finalize {name} before packaging for public review")
    record = {
        "status": "public release, unsigned" if public_ready else "private review candidate, unsigned",
        "version": VERSION,
        "source_commit": revision,
        "input_1_1_2_windows_sha256": BASE,
        "static_file_count": len(static),
        "source_manifest_sha256": digest(manifest(sources)),
        "executable_sha256": {k: digest(v) for k, v in windows.items() if k.endswith(".exe")},
        "lock_sha256": {k: digest(v) for k, v in sources.items() if k.endswith(("Cargo.lock", "pnpm-lock.yaml"))},
    }
    windows["BUILD-INFO.json"] = (json.dumps(record, indent=2, sort_keys=True) + "\n").encode()
    output.mkdir(exist_ok=True, parents=True)
    require(not any(output.iterdir()), "Use a new empty output directory")
    win = output / f"{NAME}-Windows.zip"
    src = output / f"{NAME}-source.zip"
    write_archive(win, windows)
    write_archive(src, sources)
    bundle = output / f"{NAME}.bundle"
    ref = f"refs/heads/security/{VERSION}-rc"
    require(git("rev-parse", ref).decode().strip() == revision, "Use the reviewed candidate branch")
    git("bundle", "create", str(bundle.resolve()), ref, "HEAD")
    sums = manifest({f.name: f.read_bytes() for f in [win, src, bundle]})
    (output / "SHA256SUMS.txt").write_bytes(sums)
    print(revision)
    print(sums.decode(), end="")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for key in ("reference", "engine", "launcher", "output"):
        p.add_argument(key, type=Path)
    p.add_argument("--public-ready", action="store_true",
                   help="Stage unsigned public-format bytes locally for independent review. Never publishes.")
    package(**vars(p.parse_args()))
