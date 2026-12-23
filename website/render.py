"""Build the static Linux 1.2.3 and Windows 1.2.2 site. No deployment API is used."""
import argparse
import hashlib
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent
DOWNLOAD = "https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/download/linux-v"
KIT = "ASTRAL-Linux-1.2.3-source-kit.tar.gz"
PUBLIC_KEY_HASH = "6e5a1bf7dfbd53a066bfb427a46b2047375919f50196c89453711df990a4499a"
STYLES = '<link rel="stylesheet" href="./style.css">'
PLATFORMS = """<div class="platforms" role="group" aria-label="Operating system">
        <a href="./"%s>Windows</a>
        <a href="./linux"%s>Linux</a>
      </div>
      """
HEADERS = """/updates/linux-x86_64.json
  Content-Type: application/json
  Cache-Control: no-store
/linux-SHA256SUMS.txt
  Content-Type: text/plain; charset=utf-8
  Cache-Control: no-store
/linux-SHA256SUMS.sig
  Content-Type: application/octet-stream
  Cache-Control: no-store
/linux-release.pub
  Content-Type: application/octet-stream
  Cache-Control: no-store
/linux-setup.txt
  Content-Type: text/plain; charset=utf-8
/linux-verify.txt
  Content-Type: text/plain; charset=utf-8
"""


def checked(base, path, expected):
    p = (base / path).resolve(strict=True)
    if not p.is_relative_to(base) or not p.is_file():
        raise ValueError(path)
    data = p.read_bytes()
    if hashlib.sha256(data).hexdigest() != expected:
        raise ValueError("Release input mismatch for " + path)
    return data


def one(html, before, after):
    if html.count(before) != 1:
        raise ValueError("Unexpected template at " + before)
    return html.replace(before, after)


def navigation(html, linux=False):
    marker = '<nav aria-label="Release files">'
    active = ' aria-current="page"'
    buttons = PLATFORMS % (("", active) if linux else (active, ""))
    html = one(html, marker, buttons + marker)
    return one(html, STYLES, STYLES + '\n  <link rel="stylesheet" href="./platform.css">')


def linux_page(index):
    prefix = index.split("  <main>", 1)[0]
    title = "ASTRAL Launcher 1.2.3 for Linux"
    desc = "Try VODKA Experimental or PengVIn with shared saves and optional mods. Download ASTRAL for 64-bit Linux."
    prefix = one(prefix, "ASTRAL Launcher 1.2.2 for Windows", title)
    old = next(s for s in prefix.splitlines() if '<meta name="description"' in s)
    prefix = one(prefix, old, '  <meta name="description" content="' + desc + '">')
    prefix = one(prefix, "<body>", '<body class="linux">')
    prefix = one(prefix, "./SETUP.txt", "./linux-setup.txt")
    prefix = one(prefix, "ASTRAL-1.2.2-source.zip", KIT)
    prefix = one(prefix, "Source ZIP", "Source kit")
    content = (ROOT / "linux.html.in").read_text(encoding="utf-8")
    return (navigation(prefix, True) + "  <main>\n    " + content.lstrip()).encode()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("windows", type=Path, help="Original Windows 1.2.2 site output")
    parser.add_argument("linux", type=Path, help="All six original Linux release files")
    parser.add_argument("dest", type=Path, help="New empty output path")
    parser.add_argument("--previous-feed", type=Path, help="Keep the verified Linux 1.2.2 update notice during staging")
    parser.add_argument("--previous-windows-feed", type=Path,
                        help="Retain Windows 1.2.1 metadata until both downloads have been checked")
    args = parser.parse_args()
    inputs = json.loads((ROOT / "inputs.json").read_bytes())
    output = {n: checked(args.windows.resolve(), n, h) for n, h in inputs["windows"].items()}
    if args.previous_windows_feed:
        feed = args.previous_windows_feed
        output["updates/stable.json"] = checked(feed.parent.resolve(), feed.name, inputs["previous_windows"])
    files = inputs["linux"]
    # Only these files are published with the website. Archives live on GitHub.
    for path in files:
        checked(args.linux.resolve(), path, files[path])
    index = output["index.html"].decode()
    output["linux.html"] = linux_page(index)
    for page in ("index.html", "history.html"):
        output[page] = navigation(output[page].decode()).encode()
    output["platform.css"] = (ROOT / "platform.css").read_bytes()
    output["linux-verify.txt"] = (ROOT / "linux-verify.txt").read_bytes()
    output["linux-setup.txt"] = (ROOT.parent / "FIRST-STEPS.md").read_bytes()
    output["linux-release.pub"] = checked(ROOT.parent, "astral/release.pub", PUBLIC_KEY_HASH)
    copies = {"SHA256SUMS": "linux-SHA256SUMS.txt", "SHA256SUMS.sig": "linux-SHA256SUMS.sig"}
    if args.previous_feed:
        output["updates/linux-x86_64.json"] = checked(args.previous_feed.parent.resolve(), args.previous_feed.name,
                                                        inputs["previous"]["linux-x86_64.json"])
    else:
        copies["linux-x86_64.json"] = "updates/linux-x86_64.json"
    for name, path in copies.items():
        output[path] = checked(args.linux.resolve(), name, files[name])
    output["_headers"] = output["_headers"].rstrip() + b"\n" + HEADERS.encode()
    # Keep existing public download paths working when visitors follow older links.
    links = [
        "/ASTRAL-1.2.1-Windows.zip https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/download/v1.2.1/astral-portable-v2-win64.zip 302\n",
        "/ASTRAL-1.2.1-source.zip https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/download/v1.2.1/ASTRAL-1.2.1-source.zip 302\n",
    ]
    for version, assets in (("1.2.1", inputs["earlier"]), ("1.2.2", inputs["previous"]), ("1.2.3", files)):
        for n in sorted(assets):
            if n.endswith((".deb", ".tar.gz")):
                if version not in n or not n.isascii() or "/" in n or len(n.split()) != 1:
                    raise ValueError(n)
                links.append(f"/{n} {DOWNLOAD}{version}/{n} 302\n")
    output["_redirects"] = output["_redirects"].rstrip() + b"\n" + "".join(links).encode()
    if len(links) != 11 or any(len(b) > 25_000_000 for b in output.values()):
        raise ValueError("Unexpected file set")
    dest = args.dest.resolve()
    dest.mkdir(parents=True, exist_ok=False)
    for name, data in output.items():
        target = dest / name
        target.parent.mkdir(exist_ok=True, parents=True)
        target.write_bytes(data)
    print(f"Built {len(output)} files in {dest.name}")


if __name__ == "__main__":
    main()
