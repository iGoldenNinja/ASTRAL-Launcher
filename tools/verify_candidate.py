"""Read the private archives without installing or executing any packaged application.

For independent use, inspect this script first and supply a trusted copy of
SHA256SUMS.txt. The --git option compares to an existing offline Git checkout.
"""
from pathlib import Path, PurePosixPath
import argparse
import hashlib
import json
import re
import subprocess
import zipfile


def require(ok, message):
    if not ok:
        raise ValueError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def parse(data):
    files = {}
    for line in data.decode("utf-8").splitlines():
        sha, name = line.split("  ", 1)
        require(re.fullmatch("[0-9a-f]{64}", sha) and name not in files, "Invalid checksum line")
        files[name] = sha
    return files


def check(path, expected, git_dir=None):
    require(digest(path.read_bytes()) == expected, f"Checksum mismatch for {path.name}")
    with zipfile.ZipFile(path) as z:
        entries = z.infolist()
        require(1 <= len(entries) <= 4096 and sum(i.file_size for i in entries) <= 768 << 20, "Archive limits")
        names = set()
        found = {}
        objects = {}
        for item in entries:
            name = item.filename
            key = PurePosixPath(name)
            require(not key.is_absolute() and ".." not in key.parts and key.as_posix() == name
                    and "\\" not in name and ":" not in name and name.casefold() not in names
                    and item.file_size <= 128 << 20 and (item.external_attr >> 16) == 0o100644,
                    f"Unexpected member {name}")
            names.add(name.casefold())
            if name == "CONTENTS.sha256":
                continue
            data = z.read(item)
            found[name] = digest(data)
            if git_dir:
                objects[name] = hashlib.sha1(b"blob %d\0" % len(data) + data).hexdigest()
        listing = z.read("CONTENTS.sha256")
        require(parse(listing) == found, f"File manifest mismatch for {path.name}")
        info = json.loads(z.read("BUILD-INFO.json")) if "BUILD-INFO.json" in found else None
        print(f"{path.name}  {len(found)} payload files verified")
        return digest(listing), found, objects, info


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--git", type=Path, help="Optional existing clone containing the candidate commit")
    parser.add_argument("--rebuilt-launcher", type=Path, help="Independently compiled launcher PE")
    parser.add_argument("--rebuilt-engine", type=Path, help="Independently compiled engine PE")
    args = parser.parse_args()
    require(bool(args.rebuilt_launcher) == bool(args.rebuilt_engine), "Supply both independently built PEs")
    root = args.directory
    sums = parse((root / "SHA256SUMS.txt").read_bytes())
    version = json.loads((Path(__file__).resolve().parents[1] / "launcher/source/package.json").read_bytes())["version"]
    require(re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version), "Invalid version")
    win, src = f"ASTRAL-{version}-Windows.zip", f"ASTRAL-{version}-source.zip"
    _, binaries, _, info = check(root / win, sums[win])
    source_hash, source, objects, _ = check(root / src, sums[src], args.git)
    require(info["version"] == version and info["source_manifest_sha256"] == source_hash, "Source mismatch")
    require(info["executable_sha256"] == {k: binaries[k] for k in ("app/ASTRAL.exe", "runtime/vodka.exe")},
            "Executable record mismatch")
    require(info["lock_sha256"] == {k: v for k, v in source.items() if k.endswith(("Cargo.lock", "pnpm-lock.yaml"))},
            "Lock record mismatch")
    for name in source.keys() & binaries.keys():
        require(source[name] == binaries[name], f"Shared file mismatch for {name}")
    with zipfile.ZipFile(root / src) as z:
        files = json.loads(z.read("trainer/files.json"))
    require(info.get("trainer_default") == "off" and len(files) == 12
            and source["trainer/files.json"] == info.get("trainer_manifest_sha256"), "Trainer record mismatch")
    trainer = {"trainer/" + name: values["sha256"] for name, values in files.items()}
    require({k: v for k, v in binaries.items() if k.startswith("trainer/")} == trainer == info["trainer_sha256"],
            "Unexpected trainer payload")
    for key in files:
        if key not in ("mods/Astral.asi", "mods/ViceHook.dll"):
            require(source["trainer/payload/" + key] == trainer["trainer/" + key], "Trainer source mismatch")
    revision = info["source_commit"]
    require(re.fullmatch("[0-9a-f]{40}", revision), "Invalid source commit")
    bundle = root / f"ASTRAL-{version}.bundle"
    require(digest(bundle.read_bytes()) == sums[bundle.name], "Offline Git bundle checksum mismatch")
    print("Offline Git bundle checksum verified")
    if args.git:
        ref = f"refs/heads/security/{version}-rc"
        heads = subprocess.check_output(["git", "-C", str(args.git), "bundle", "list-heads",
                                         str(bundle.resolve()), ref]).decode().split()
        require(heads == [revision, ref], "Bundle candidate branch differs from source revision")
        tree = subprocess.check_output(["git", "-C", str(args.git), "ls-tree", "-r", "-z", revision])
        files = {}
        for line in tree.rstrip(b"\0").split(b"\0"):
            metadata, name = line.split(b"\t", 1)
            mode, kind, oid = metadata.decode().split()
            require(kind == "blob" and mode in ("100644", "100755"), "Unsupported Git entry")
            files[name.decode()] = oid
        require(objects == files, "Git content differs from the source archive")
        print(f"Committed source bytes verified at {revision}")
    if args.rebuilt_launcher:
        checks = []
        for name, path in (("app/ASTRAL.exe", args.rebuilt_launcher), ("runtime/vodka.exe", args.rebuilt_engine)):
            actual = digest(path.read_bytes())
            expected = binaries[name]
            checks.append(actual == expected)
            print(f"{name}  expected {expected}  rebuilt {actual}  exact match {checks[-1]}")
        require(all(checks), "Rebuilt executable bytes differ from the kit")
    print("Integrity only. No publisher identity or source-to-binary attestation is implied.")


if __name__ == "__main__":
    main()
