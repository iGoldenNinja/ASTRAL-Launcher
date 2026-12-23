"""Release metadata for the two supported projects. No library scans or installs here."""
from __future__ import annotations
import base64
from dataclasses import replace
from functools import lru_cache
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tempfile

from . import channel
from .core import MIB, Problem, parse_json, require

# Same Ed25519 key as the publisher's installer. Only prehashed Minisign lists.
HOMESTEAD_KEY = "RWR9rao59JUWNaJbhNz5VBp6OtXHDqxzjT6vvdp7iNylkAHDfs3UoWFJ"
RELEASES = "https://git.gtahub.st/api/v1/repos/seven/homestead/releases/tags/"
WEATHER_LATEST = channel.API + "mirrox1337/random-weather/releases/latest"
ATTACHMENT = "https://git.gtahub.st/attachments/"
RECEIPT_LIMIT = 16384
BAD = "Could not verify the mod release. Your installed files are unchanged."


def _decode(text):
    try:
        return base64.b64decode(text, validate=True)
    except (TypeError, ValueError) as exc:
        raise Problem(BAD) from exc


def _verify(data, signature):
    # Use the same system OpenSSL as the Linux updater. Validate both the
    # original list and the Minisign trusted comment, without invoking a shell.
    require(0 < len(data) <= 4096 and 0 < len(signature) <= 4096, BAD)
    lines = signature.splitlines()
    prefix = b"trusted comment: "
    require(len(lines) == 4 and lines[0].startswith(b"untrusted comment: ")
            and lines[2].startswith(prefix), BAD)
    key, signed, comment_sig = map(_decode, (HOMESTEAD_KEY, lines[1], lines[3]))
    require(len(key) == 42 and key[:2] == b"Ed" and len(signed) == 74 and signed[:2] == b"ED"
            and signed[2:10] == key[2:10] and len(comment_sig) == 64, BAD)
    tool = "/usr/bin/openssl"
    require(Path(tool).is_file(), "Install OpenSSL 3 to verify Homestead updates.")
    with tempfile.TemporaryDirectory(prefix="astral-verify-mod-") as d:
        pub, msg, sig = (Path(d)/name for name in ("key.der", "message", "signature"))
        pub.write_bytes(bytes.fromhex("302a300506032b6570032100") + key[10:])
        for payload, proof in ((hashlib.blake2b(data).digest(), signed[10:]),
                               (signed[10:] + lines[2][len(prefix):], comment_sig)):
            msg.write_bytes(payload)
            sig.write_bytes(proof)
            verified = subprocess.run([tool, "pkeyutl", "-verify", "-pubin", "-inkey", str(pub),
                                       "-keyform", "DER", "-rawin", "-in", str(msg), "-sigfile", str(sig)],
                                      stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                      timeout=10, env={"PATH": "/usr/bin:/bin", "LC_ALL": "C"})
            require(verified.returncode == 0, "Invalid Homestead signature. Nothing was installed.")


def _release(base, version, size, sha, url):
    channel.version(version)
    homestead = base.key == "homestead"
    require(type(size) is int and 0 < size <= (192 if homestead else 4)*MIB
            and isinstance(sha, str) and re.fullmatch("[0-9a-f]{64}", sha), BAD)
    if version == base.version:
        require((size, sha) == (base.size, base.sha), "The publisher changed a pinned version. Check again later.")
        return base
    # For a newer version, these are ceilings. The actual layout and
    # architecture are checked before the local active receipt is replaced.
    return replace(base, version=version, size=size, sha=sha, url=url,
                   count=8192 if homestead else 32, unpacked=(384 if homestead else 8)*MIB)


@lru_cache(maxsize=12)
def restore(base, engine, blob):
    """Rebuild an approved release without trusting a path or URL from disk."""
    require(isinstance(blob, bytes) and len(blob) <= RECEIPT_LIMIT, BAD)
    record = parse_json(blob)
    require(isinstance(record, dict), BAD)
    if base.key == "homestead":
        require(engine in ("vodka", "pengvin") and record.keys() == {"list", "signature", "uuid"}
                and isinstance(record["uuid"], str) and re.fullmatch(
                    r"[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}", record["uuid"]), BAD)
        data, signature = _decode(record["list"]), _decode(record["signature"])
        v, size, sha = _homestead(engine, data, signature)
        return _release(base, v, size, sha, ATTACHMENT+record["uuid"])
    require(base.key == "random-weather" and engine == "pengvin"
            and record.keys() == {"version", "size", "sha256"}, BAD)
    v = record["version"]
    channel.version(v)
    url = f"{base.page}/releases/download/v{v}/random-weather-{v}.tar.gz"
    return _release(base, v, record["size"], record["sha256"], url)


@lru_cache(maxsize=8)
def _homestead(engine, data, signature):
    _verify(data, signature)
    first = b"Homestead PengVIn x86_64 1" if engine == "pengvin" else b"Homestead mod 1"
    match = re.fullmatch(re.escape(first)+rb"\nversion ([0-9.]{5,17})\nsize ([1-9][0-9]{0,8})\nsha256 ([a-f0-9]{64})\n?", data)
    require(match, "Wrong Homestead platform or unsupported update list.")
    version, size, sha = (field.decode("ascii") for field in match.groups())
    channel.version(version)
    return version, int(size), sha


def _asset(base, info, version, name):
    tag = "v"+version
    require(isinstance(info, dict) and info.get("draft") is False and info.get("prerelease") is False
            and info.get("tag_name") == tag and info.get("html_url") == base.page+"/releases/tag/"+tag
            and isinstance(info.get("assets"), list), BAD)
    matches = [a for a in info["assets"] if isinstance(a, dict)
               and isinstance(a.get("name"), str) and a["name"].casefold() == name.casefold()]
    require(len(matches) == 1 and matches[0]["name"] == name and matches[0].get("browser_download_url")
            == f"{base.page}/releases/download/{tag}/{name}", BAD)
    return matches[0]


def latest(base, engine, get):
    """Fetch small public metadata only. Call again after explicit approval."""
    if base.key == "homestead":
        require(engine in ("vodka", "pengvin"), BAD)
        pg = engine == "pengvin"
        source = base.page+"/raw/branch/main/update/"+("pengvin.txt" if pg else "mod.txt")
        data, sig = get(source, 4096), get(source+".minisig", 4096)
        version, size, _ = _homestead(engine, data, sig)
        release = parse_json(get(RELEASES+"v"+version, MIB))
        name = "Homestead-"+version+("-pengvin.zip" if pg else ".zip")
        row = _asset(base, release, version, name)
        require(type(row.get("size")) is int and row["size"] == size, BAD)
        record = {"list":base64.b64encode(data).decode(), "signature":base64.b64encode(sig).decode(),
                  "uuid":row.get("uuid")}
    else:
        require(base.key == "random-weather" and engine == "pengvin", BAD)
        info = parse_json(get(WEATHER_LATEST, MIB))
        require(isinstance(info, dict) and isinstance(info.get("tag_name"), str), BAD)
        version = info["tag_name"].removeprefix("v")
        channel.version(version)
        row = _asset(base, info, version, f"random-weather-{version}.tar.gz")
        digest = row.get("digest")
        require(row.get("state") == "uploaded" and isinstance(digest, str)
                and digest.startswith("sha256:"), BAD)
        record = {"version":version, "size":row.get("size"), "sha256":digest[7:]}
    receipt = json.dumps(record, sort_keys=True, separators=(",", ":")).encode()
    return restore(base, engine, receipt), receipt
