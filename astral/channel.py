"""Linux-only signed feed. Upstream changes are notices, never an instruction to install HEAD."""
from __future__ import annotations
import base64
from concurrent.futures import ThreadPoolExecutor
import hashlib
import io
import json
import os
from pathlib import Path
import re
import shutil
import ssl
import subprocess
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request

from . import VERSION, VODKA, REVISION
from .core import (MIB, ROOT, Problem, require, read_bytes, parse_json, digest, private,
                   inventory, atomic, write_json)

SITE = "https://astral-launcher-win.pages.dev"
FEED = SITE + "/updates/linux-x86_64.json"
PROJECT = "iGoldenNinja/ASTRAL-Launcher"
API = "https://api.github.com/repos/"
VODKA_PAGE = "https://git.gtahub.st/github/skuza-oss--vodka"
UPSTREAM = "https://git.gtahub.st/api/v1/repos/github/skuza-oss--vodka/releases/latest"
RID = "rad:z2K8fticzSEZb5PF9YDFk2GHY3V3b"
DELEGATE = "z6MkkqggdCL9gzKmDcrEYVjT4NW5TbB8E6jmkrnW34sj9oih"
# Iris redirects to Oak. Check two independent hosts for the same delegate.
NODES = ("oak.radicle.garden", "seed.pipapo.org")
ALLOWED = {"astral-launcher-win.pages.dev", "git.gtahub.st", "api.github.com", "github.com",
           "release-assets.githubusercontent.com", "objects.githubusercontent.com", *NODES}
PUB = ROOT / "astral" / "release.pub"
KEY_HASH = "6e5a1bf7dfbd53a066bfb427a46b2047375919f50196c89453711df990a4499a"
CHANNEL = "linux-x86_64"
CAP = 320*MIB
SCHEMA = {"format", "channel", "version", "vodka", "pengvin", "pengvin_revision",
          "size", "sha256", "tree", "notes"}


def version(value):
    require(isinstance(value, str) and re.fullmatch(r"(?:0|[1-9]\d{0,4})(?:\.(?:0|[1-9]\d{0,4})){2}", value, re.ASCII),
            "Invalid release version.")
    return tuple(map(int, value.split(".")))


def name(v):
    version(v)
    return f"ASTRAL-Linux-{v}-x86_64.tar.gz"


def url(v):
    return f"https://github.com/{PROJECT}/releases/download/linux-v{v}/{name(v)}"


def site_url(v):
    return SITE + "/" + name(v)


def verify_url(value):
    address = urllib.parse.urlsplit(value)
    require(address.scheme == "https" and address.hostname in ALLOWED and address.port in (443, None)
            and address.username is None and address.password is None and not address.fragment,
            "Unexpected update host. Nothing was installed.")


class Redirects(urllib.request.HTTPRedirectHandler):
    max_redirections = 3
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        verify_url(newurl)
        require(not req.full_url.startswith(SITE+"/"), "Unexpected ASTRAL website redirect.")
        parsed, dest = urllib.parse.urlsplit(req.full_url), urllib.parse.urlsplit(newurl)
        require((parsed.hostname == dest.hostname and parsed.hostname != "git.gtahub.st") or parsed.hostname == "github.com" and
                dest.hostname in {"release-assets.githubusercontent.com", "objects.githubusercontent.com"},
                "Unexpected update redirect.")
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def fetch(address, cap=MIB, out=None, report=None):
    """Public GET only. Never attach tokens, game/device data or a GitHub login."""
    verify_url(address)
    request = urllib.request.Request(address, headers={"User-Agent": "ASTRAL-Linux",
                                                      "Accept-Encoding": "identity"})
    dest = out if out is not None else io.BytesIO()
    count = 0
    start = time.monotonic()
    with urllib.request.build_opener(Redirects()).open(request, timeout=12 if out is None else 35) as response:
        verify_url(response.geturl())
        length = response.getheader("Content-Length", "")
        site_package = address.startswith(SITE + "/ASTRAL-Linux-")
        if site_package:
            expected = response.getheader("X-Astral-SHA256", "")
            require(response.geturl() == address and response.getheader("X-Astral-Source") == "r2"
                    and length == str(cap) and re.fullmatch("[a-f0-9]{64}", expected),
                    "Unexpected package response from ASTRAL.")
            content = hashlib.sha256()
        require(response.status == 200 and (not length or length.isdigit() and int(length) <= cap),
                "Unexpected update response or size.")
        while True:
            block = response.read(min(262144, cap+1-count))
            if not block:
                break
            count += len(block)
            require(count <= cap and time.monotonic()-start < (30 if out is None else 1800),
                    "Update transfer exceeded its limit.")
            if site_package:
                content.update(block)
            dest.write(block)
            if report:
                report(f"Downloading Linux update · {count*100//cap}%")
        require(not length or count == int(length), "Incomplete response. The current version is still active.")
        if site_package:
            require(content.hexdigest() == expected, "Website archive checksum mismatch. Nothing was installed.")
    return dest.getvalue() if out is None else count


def download_release(m, out, report, get=fetch):
    """Only the already approved GitHub asset is eligible as a transport backup."""
    route = site_url(m["version"])
    try:
        return get(route, m["size"], out, report)
    except urllib.error.HTTPError as exc:
        if exc.code not in (404, 408, 429) and not 500 <= exc.code < 600:
            raise
    except urllib.error.URLError as exc:
        if isinstance(exc.reason, ssl.SSLError):
            raise
    except (TimeoutError, ConnectionError):
        pass
    require(out.tell() == 0, "Download interrupted. Your working copy is unchanged.")
    if report:
        report("Website unavailable. Using the verified GitHub download…")
    return get(url(m["version"]), m["size"], out, report)


def _signature(message, signature):
    require(digest(PUB, 2048) == KEY_HASH and len(signature) == 64, "Unexpected release key or signature.")
    tool = Path("/usr/bin/openssl")
    require(tool.is_file(), "Install OpenSSL 3 to verify Linux updates.")
    with tempfile.TemporaryDirectory(prefix="astral-verify-") as d:
        msg, sig = Path(d)/"manifest", Path(d)/"signature"
        msg.write_bytes(message)
        sig.write_bytes(signature)
        verified = subprocess.run([str(tool), "pkeyutl", "-verify", "-pubin", "-inkey", str(PUB), "-rawin",
                                   "-in", str(msg), "-sigfile", str(sig)],
                                  stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                  timeout=10, env={"PATH": "/usr/bin:/bin", "LC_ALL": "C"})
        require(verified.returncode == 0, "Could not authenticate the Linux release. Nothing was installed.")


def decode(envelope):
    require(isinstance(envelope, bytes) and len(envelope) <= 32768, "Invalid Linux update notice.")
    outer = parse_json(envelope)
    require(isinstance(outer, dict) and outer.keys() == {"signed", "signature"}, "Invalid signed envelope.")
    try:
        message, signature = (base64.b64decode(outer[k], validate=True) for k in ("signed","signature"))
    except (TypeError, ValueError) as exc:
        raise Problem("Invalid signature encoding.") from exc
    _signature(message, signature)
    m = parse_json(message)
    require(isinstance(m, dict) and m.keys() == SCHEMA and type(m["format"]) is int and m["format"] == 1
            and m["channel"] == CHANNEL, "This release belongs to a different platform.")
    for key in ("version", "vodka", "pengvin"):
        version(m[key])
    for key in ("tree", "sha256", "pengvin_revision"):
        require(isinstance(m[key], str) and re.fullmatch("[0-9a-f]{"+("40" if key == "pengvin_revision" else "64")+"}", m[key]),
                "Incomplete release identifiers.")
    require(type(m["size"]) is int and 0 < m["size"] <= CAP and isinstance(m["notes"], list)
            and 0 < len(m["notes"]) <= 12 and all(isinstance(s, str) and 0 < len(s) <= 350
            and s.isprintable() for s in m["notes"]), "Invalid package size or notes.")
    return m


def github(m, get=fetch):
    tag = "linux-v"+m["version"]
    info = parse_json(get(API+PROJECT+"/releases/tags/"+tag))
    require(isinstance(info, dict) and info.get("tag_name") == tag and info.get("draft") is False
            and isinstance(info.get("assets"), list), "Linux release is not public on GitHub.")
    files = {a["name"].lower():a for a in info["assets"] if isinstance(a, dict) and isinstance(a.get("name"), str)}
    require(len(files)==len(info["assets"]) and "astral-win64.zip" not in files, "Unexpected release assets.")
    pkg = files.get(name(m["version"]).lower(), {})
    require(pkg.get("size")==m["size"] and pkg.get("state")=="uploaded"
            and pkg.get("digest")=="sha256:"+m["sha256"] and pkg.get("browser_download_url")==url(m["version"]),
            "Website and GitHub disagree on the Linux archive. Nothing was installed.")


def official(get=fetch):
    try:
        envelope = get(FEED, 32768)
    except urllib.error.HTTPError as e:
        if e.code == 404:
            return "No public Linux release listed yet.", None
        raise
    if envelope.lstrip().lower().startswith((b"<!doctype html", b"<html")):
        return "No Linux feed here yet. Windows updates are ignored.", None
    m = decode(envelope)
    if version(m["version"]) <= version(VERSION):
        return f"Up to date · Linux {VERSION}", None
    github(m, get)
    return "Update available · "+m["version"], envelope


def vodka(get=fetch):
    info = parse_json(get(UPSTREAM))
    require(info.get("draft") is False and info.get("prerelease") is False, "No stable release.")
    tag = info["tag_name"].removeprefix("v")
    require(info["tag_name"] == "v"+tag and info.get("html_url") == VODKA_PAGE+"/releases/tag/v"+tag,
            "Unexpected VODKA project or tag.")
    if version(tag) <= version(VODKA):
        return "Up to date · "+VODKA
    name = "vodka-linux-x86_64.tar.gz"
    matches = [row for row in info["assets"] if row.get("name") == name]
    available = len(matches) == 1 and matches[0].get("browser_download_url") == (
        VODKA_PAGE+"/releases/download/v"+tag+"/"+name)
    return ("New upstream "+tag+" · awaiting a checked Linux bundle." if available
            else "New upstream tag, no matching Linux archive.")


def node(host, get):
    meta = parse_json(get(f"https://{host}/api/v1/repos/{RID}/remotes/{DELEGATE}"))
    rev = meta["heads"]["main"]
    require(meta.get("id") == DELEGATE and meta.get("delegate") is True and
            meta["refs"]["refs/heads/main"] == rev and re.fullmatch("[0-9a-f]{40}", rev),
            "Unexpected PengVIn revision.")
    return rev


def pengvin(get=fetch):
    with ThreadPoolExecutor(2) as pool:
        a, b = pool.map(lambda h: node(h, get), NODES)
    require(a == b, "Radicle nodes disagree. Staying on the bundled revision.")
    return "Up to date · "+a[:8] if a == REVISION else "Different upstream revision "+a[:8]+" · awaiting a checked Linux bundle."


def scan(get=fetch):
    statuses, candidate = {}, None
    with ThreadPoolExecutor(3) as pool:
        requests = {key: pool.submit(fn, get) for key,fn in
                    (("launcher",official),("vodka",vodka),("pengvin",pengvin))}
        for key, job in requests.items():
            try:
                result = job.result()
                if key == "launcher":
                    statuses[key], candidate = result
                else:
                    statuses[key] = result
            except Problem as exc:
                statuses[key] = str(exc)
            except Exception:
                statuses[key] = "Couldn’t reach a verified source. Try again later."
    return statuses, candidate
