"""Add verified R2 download routes to the static site produced by ../render.py."""
import argparse
import base64
import hashlib
import json
import re
import shutil
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = "https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/download"
PROJECT = "astral-launcher-win"
CONFIG = """name = "astral-launcher-win"
compatibility_date = "2026-12-14"
pages_build_output_dir = "./public"

[[r2_buckets]]
binding = "RELEASES"
bucket_name = "astral-launcher-releases"

[[env.production.r2_buckets]]
binding = "RELEASES"
bucket_name = "astral-launcher-releases"
"""


def check(b, message):
    if not b:
        raise ValueError(message)


def validate(files, preview):
    check(0 < len(files) <= 95, "Unexpected number of routes")
    for path, item in files.items():
        name = item["name"]
        check(path == "/" + name, "Route and filename differ")
        match = re.fullmatch(r"releases/(windows|linux)/([0-9]+\.[0-9]+\.[0-9]+)/([0-9a-f]{64})/([a-zA-Z0-9_.-]+)", item["key"])
        check(match is not None, "Invalid object key")
        platform, version, digest, filename = match.groups()
        check(name == filename and item["sha256"] == digest, "Key mismatch")
        check(isinstance(item["size"], int) and 1 < item["size"] < 500 * 1024**2, "Invalid size")
        if platform == "windows":
            allowed = {f"ASTRAL-{version}-Windows.zip": "application/zip"}
            github = f"{REPO}/v{version}/astral-portable-v2-win64.zip"
        else:
            allowed = {f"ASTRAL-Linux-{version}-x86_64.tar.gz": "application/gzip",
                       f"astral-launcher-linux_{version}-1_amd64.deb": "application/vnd.debian.binary-package"}
            github = f"{REPO}/linux-v{version}/{name}"
        check(name in allowed and allowed[name] == item["mime"], "Invalid package")
        check(item["github"] == github, "Source mismatch")
        check(preview or re.fullmatch("[A-Za-z0-9_-]{12,150}", item.get("version", "")), "Pin verified R2 versions")


def emit(path, value):
    path.write_bytes(value.encode("utf8"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("site", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--manifest", type=Path, default=HERE / "packages.json")
    parser.add_argument("--preview", action="store_true", help="Only on a separate preview hostname for read-back checks")
    args = parser.parse_args()
    files = json.loads(args.manifest.read_bytes())
    validate(files, args.preview)
    base, output = args.site.resolve(), args.destination.resolve()
    check(not output.exists() and not output.is_relative_to(base), "Choose a new output directory outside the site")
    check(all(not (base / n).exists() for n in ("_worker.js", "_routes.json", "functions")), "Use the static site")
    redirects = []
    matched = set()
    for line in (base / "_redirects").read_text(encoding="utf8").splitlines():
        src, dest, code = line.split()
        if src in files:
            check(src not in matched and code == "302" and files[src]["github"] == dest, "Unexpected mirror")
            matched.add(src)
        else:
            redirects.append(line)
    check(matched == files.keys(), "Every R2 download must have a matching original release")
    required = []
    for filename in ("SHA256SUMS.txt", "linux-SHA256SUMS.txt"):
        for line in (base / filename).read_text(encoding="utf8").splitlines():
            digest, name = line.split()
            if name.endswith(("-Windows.zip", ".deb", "-x86_64.tar.gz")):
                check(files["/" + name]["sha256"] == digest, "Published checksum mismatch for " + name)
                required.append(name)
    check(len(set(required)) == len(required) == 3, "Check the Windows and Linux package lists")
    feed = json.loads((base / "updates/stable.json").read_bytes())
    # Staging keeps both previous notices. Validate their package routes too.
    # This is an inventory check. Verify the detached signatures separately.
    envelope = json.loads((base / "updates/linux-x86_64.json").read_bytes())
    linux = json.loads(base64.b64decode(envelope["signed"], validate=True))
    check(set(feed) == {"schema", "version", "size", "sha256"} and feed["schema"] == 1, "Windows schema mismatch")
    check(linux["channel"] == "linux-x86_64" and linux["format"] == 1, "Linux schema mismatch")
    for notice, path in [(feed, "/ASTRAL-" + feed["version"] + "-Windows.zip"),
                         (linux, "/ASTRAL-Linux-" + linux["version"] + "-x86_64.tar.gz")]:
        check(path in files and files[path]["sha256"] == notice["sha256"]
              and files[path]["size"] == notice["size"], "Update feed mismatch for " + path)
    public = output / "public"
    shutil.copytree(base, public)
    emit(output / "wrangler.toml", CONFIG)
    emit(public / "_redirects", "\n".join(redirects) + "\n")
    emit(public / "_routes.json", json.dumps({"version": 1, "include": sorted(files), "exclude": []}, indent=2)+"\n")
    code = (HERE / "worker.mjs").read_text(encoding="utf8")
    code = code.replace("/* RELEASES */ {}", json.dumps(files, sort_keys=True))
    code = code.replace("/* PREVIEW */ false", "true" if args.preview else "false")
    code = code.replace("export function byteRange", "function byteRange").replace("export async function serve", "async function serve")
    emit(public / "_worker.js", code)
    for page, marker, text in [
        ("index.html", "<p>ASTRAL leaves NVIDIA application profiles", "The Windows ZIP comes from Cloudflare R2."),
        ("linux.html", "<p>For a local rebuild,", "The installer and portable archive come from Cloudflare R2.")]:
        target = public / page
        html = target.read_text(encoding="utf8")
        refs = set(re.findall(re.escape(REPO.replace("/download", "/tag")) + r"/((?:linux-)?v[0-9.]+)", html))
        refs = {tag for tag in refs if tag.startswith("linux-") == (page == "linux.html")}
        if page == "index.html" and marker not in html:
            marker = '<div class="tip">'
        check(refs and html.count(marker) == 1, "Unexpected release page")
        tag = max(refs, key=lambda t: tuple(int(n) for n in t.split("v")[-1].split(".")))
        link = REPO.replace("/download", "/tag/") + tag
        detail = f'<p>{text} The same files are available on <a href="{link}">GitHub</a>.</p>\n        '
        if marker.startswith("<div"):
            emit(target, html.replace(marker, marker + "\n        " + detail.rstrip()))
        else:
            emit(target, html.replace(marker, detail + marker))
    for filename in ["updates/stable.json", "updates/linux-x86_64.json", "history.json", "linux-SHA256SUMS.sig"]:
        check((public / filename).read_bytes() == (base / filename).read_bytes(), filename)
    print("Built", len(files), "R2 routes. Worker SHA-256", hashlib.sha256(code.encode()).hexdigest())


if __name__ == "__main__":
    main()
