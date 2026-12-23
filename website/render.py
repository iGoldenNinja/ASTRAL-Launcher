"""Build the static Linux 1.2.5 and Windows 1.2.4 site. No deployment API is used."""
import argparse
import hashlib
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent
DOWNLOAD = "https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/download/linux-v"
KIT = "ASTRAL-Linux-1.2.5-source-kit.tar.gz"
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


def linux_page(index, stories):
    if type(stories) is not bool:
        raise ValueError("Expected the release’s Linux save feature flag")
    prefix = index.split("  <main>", 1)[0]
    title = "ASTRAL Launcher 1.2.5 for Linux"
    if stories:
        desc = "Find VODKA and LARP saves on local drives and share your progress between VODKA and PengVIn on Linux."
        intro = "Find your VODKA and LARP saves on local drives. Review a profile before sharing a copy between VODKA and PengVIn."
        choices = ("<p><strong>Choose where to start</strong> · In <strong>Saves</strong>, choose "
                   "<strong>Latest</strong> for your main saves. Select <strong>Pin</strong> on a slot to start "
                   "from a fresh copy each time you press Play. <strong>New Prologue</strong> starts a separate "
                   "story. Choose <strong>Continue latest</strong> to keep playing that story. Both engines "
                   "use the same selection.</p>\n        ")
    else:
        desc = "Try VODKA Experimental or PengVIn with shared saves and optional mods. Download ASTRAL for 64-bit Linux."
        intro = "Play with VODKA or PengVIn, share saves between engines and manage supported mods. You can also share your game on Discord."
        choices = ""
    prefix = one(prefix, "ASTRAL Launcher 1.2.4 for Windows", title)
    old = next(s for s in prefix.splitlines() if '<meta name="description"' in s)
    prefix = one(prefix, old, '  <meta name="description" content="' + desc + '">')
    prefix = one(prefix, "<body>", '<body class="linux">')
    prefix = one(prefix, "./SETUP.txt", "./linux-setup.txt")
    prefix = one(prefix, "ASTRAL-1.2.4-source.zip", KIT)
    prefix = one(prefix, "Source ZIP", "Source kit")
    content = (ROOT / "linux.html.in").read_text(encoding="utf-8")
    content = one(one(content, "@INTRO@", intro), "@STORY_CHOICES@", choices)
    return (navigation(prefix, True) + "  <main>\n    " + content.lstrip()).encode()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("windows", type=Path, help="Original Windows 1.2.4 site output")
    parser.add_argument("linux", type=Path, help="All six original Linux release files")
    parser.add_argument("dest", type=Path, help="New empty output path")
    parser.add_argument("--previous-feed", type=Path, help="Keep the verified Linux 1.2.4 update notice during staging")
    parser.add_argument("--previous-windows-feed", type=Path,
                        help="Retain Windows 1.2.3 metadata until both downloads have been checked")
    args = parser.parse_args()
    if bool(args.previous_feed) != bool(args.previous_windows_feed):
        raise ValueError("Use the previous notices together")
    inputs = json.loads((ROOT / "inputs.json").read_bytes())
    output = {n: checked(args.windows.resolve(), n, h) for n, h in inputs["windows"].items()}
    if args.previous_windows_feed:
        feed = args.previous_windows_feed
        output["updates/stable.json"] = checked(feed.parent.resolve(), feed.name, inputs["previous_windows"])
    files = inputs["linux"]
    # Only these files are published with the website. Archives live on GitHub.
    for path in files:
        checked(args.linux.resolve(), path, files[path])
    if set(files) != {KIT, "ASTRAL-Linux-1.2.5-x86_64.tar.gz", "astral-launcher-linux_1.2.5-1_amd64.deb",
                      "linux-x86_64.json", "SHA256SUMS", "SHA256SUMS.sig"}:
        raise ValueError("Unexpected Linux assets")
    index = output["index.html"].decode()
    output["linux.html"] = linux_page(index, inputs["linux_stories"])
    for page in ("index.html", "history.html"):
        output[page] = navigation(output[page].decode()).encode()
    output["platform.css"] = (ROOT / "platform.css").read_bytes()
    output["linux-verify.txt"] = (ROOT / "linux-verify.txt").read_bytes()
    output["linux-setup.txt"] = checked(ROOT.parent, "FIRST-STEPS.md", inputs["guide"])
    output["linux-release.pub"] = checked(ROOT.parent, "astral/release.pub", PUBLIC_KEY_HASH)
    copies = {"SHA256SUMS": "linux-SHA256SUMS.txt", "SHA256SUMS.sig": "linux-SHA256SUMS.sig"}
    if args.previous_feed:
        output["updates/linux-x86_64.json"] = checked(args.previous_feed.parent.resolve(), args.previous_feed.name,
                                                        inputs["linux_history"]["1.2.4"]["linux-x86_64.json"])
    else:
        copies["linux-x86_64.json"] = "updates/linux-x86_64.json"
    for name, path in copies.items():
        output[path] = checked(args.linux.resolve(), name, files[name])
    output["_headers"] = output["_headers"].rstrip() + b"\n" + HEADERS.encode()
    # Keep existing public download paths working when visitors follow older links.
    previous = inputs["linux_history"]
    if set(previous) != {"1.2.1", "1.2.2", "1.2.3", "1.2.4"}:
        raise ValueError("Unexpected Linux release history")
    links = output["_redirects"].decode().splitlines()
    release = "https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/download/"
    for version in ("1.2.1", "1.2.2", "1.2.3"):
        links.extend([
            f"/ASTRAL-{version}-Windows.zip {release}v{version}/astral-portable-v2-win64.zip 302",
            f"/ASTRAL-{version}-source.zip {release}v{version}/ASTRAL-{version}-source.zip 302",
        ])
    for version, assets in sorted({**previous, "1.2.5": files}.items()):
        names = [f"ASTRAL-Linux-{version}-source-kit.tar.gz", f"ASTRAL-Linux-{version}-x86_64.tar.gz",
                 f"astral-launcher-linux_{version}-1_amd64.deb"]
        for n in names:
            if n not in assets:
                raise ValueError("Missing Linux download record " + n)
            links.append(f"/{n} {DOWNLOAD}{version}/{n} 302")
    if len(links) != 23 or len({r.split()[0] for r in links}) != 23 or any(
            not r.split()[1].startswith(release) or r.split()[2:] != ["302"]
            or "astral-win64.zip" in r.lower() for r in links):
        raise ValueError("Unexpected release URL")
    if any(len(b) > 25_000_000 for b in output.values()):
        raise ValueError("Oversize static file")
    output["_redirects"] = ("\n".join(links)+"\n").encode()
    dest = args.dest.resolve()
    dest.mkdir(parents=True, exist_ok=False)
    for name, data in output.items():
        target = dest / name
        target.parent.mkdir(exist_ok=True, parents=True)
        target.write_bytes(data)
    print(f"Built {len(output)} files in {dest.name}")


if __name__ == "__main__":
    main()
