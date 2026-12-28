"""Stage ASTRAL offline. Publication requires exact-file authorization and --publish."""
import argparse
from html import escape
import io
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time
import zipfile

from verify_candidate import digest, parse, require

ROOT = Path(__file__).resolve().parents[1]
REPO = "iGoldenNinja/ASTRAL-Launcher"
PROJECT = "astral-launcher-win"
SITE = f"https://{PROJECT}.pages.dev/"
FEED = "updates/stable.json"
# The 1.1.2 updater only accepts the legacy filename. Never publish it again.
WIN = "astral-portable-v2-win64.zip"
LEGACY = "astral-win64.zip"
PUBLIC = "public release, unsigned"
PRIVATE = "private review candidate, unsigned"
MIGRATION = (
    "Upgrading from 1.1.2 or an unapproved build? Skip the old updater. "
    "Back up your saves separately. Extract the ZIP into a new, empty NTFS folder. "
    "Select Install essentials for fresh runtimes, then import only your saves. "
    "Never copy old DLLs."
)
NOTICE = ("**Clean install required**\n\n" + MIGRATION + "\n").encode()
STATIC = ("style.css", "theme.js", "assets/horizon-day.png", "assets/horizon-night.png",
          "assets/horizon-star.svg", "assets/inter-latin.woff2", "assets/Inter-OFL.txt")


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT).decode().strip()


def version_tuple(version):
    require(re.fullmatch(r"(?:0|[1-9]\d{0,8})(?:\.(?:0|[1-9]\d{0,8})){2}", version, re.ASCII),
            "Expected a stable major.minor.patch number")
    return tuple(map(int, version.split(".")))


def checksums(files):
    return "".join(f"{digest(data)}  {name}\n" for name, data in sorted(files.items())).encode()


def check_asset_names(version, names):
    """Reject the legacy updater path even as a secondary or case-variant upload."""
    names = list(names)
    require(all(name.casefold() != LEGACY for name in names), "Legacy 1.1.2 updater asset forbidden")
    expected = {WIN, f"ASTRAL-{version}-source.zip", "SHA256SUMS.txt"}
    require(len(names) == len(expected) and set(names) == expected, "Unexpected or missing release asset")


def check_assets(version, assets):
    check_asset_names(version, assets)
    expected = checksums({name: data for name, data in assets.items() if name != "SHA256SUMS.txt"})
    require(assets["SHA256SUMS.txt"] == expected, "Unexpected GitHub checksum list")


def check_notice(notes):
    normalized = notes.replace(b"\r\n", b"\n")
    require(normalized.startswith(NOTICE) and normalized[len(NOTICE):].strip(),
            "Start release notes with the clean-install warning from MIGRATION-NOTICE.md")
    return normalized.rstrip(b"\n")


def history_files(version, assets, html, public):
    """History is read-only. Never put rollback choices in the stable update feed."""
    static = ROOT / "website"
    prior = json.loads((static / "history.json").read_bytes())
    records = []
    if public:
        records.append({
            "version": version, "windows_sha256": digest(assets[WIN]),
            "source_sha256": digest(assets[f"ASTRAL-{version}-source.zip"]),
            "notes": "Prepare Shaders remembers which large game archives contain no shaders and can skip them on repeat scans if they are unchanged. This release keeps the same replacement shaders, optional trainer and RTX 5080 protection.",
            "compatibility": "On 1.1.4, 1.1.5 or 1.2.0 through 1.2.4, use Check now to review the update. From 1.1.2 or an unofficial build, install in a new, empty NTFS folder. Faster repeat scans require a local NTFS drive."
        })
    records += [entry for entry in prior if version_tuple(entry["version"]) < version_tuple(version)]
    cards = []
    last = None
    for record in records:
        v = record["version"]
        number = version_tuple(v)
        require(last is None or last > number, "History must be unique and descending")
        last = number
        for field in ("source_sha256", "windows_sha256"):
            require(re.fullmatch(r"[0-9a-f]{64}", record[field]), "Missing history hash")
        tag = f"https://github.com/{REPO}/releases/tag/v{v}"
        release = f"https://github.com/{REPO}/releases/download/v{v}/"
        # 1.1.2 remains accessible only through its original historical page.
        win = (f'<a href="{release}{WIN}">Windows ZIP</a>' if v != "1.1.2"
               else f'<a href="{tag}">Legacy download page</a>')
        marker = " · Current" if public and v == version else ""
        cards.append(f"""    <article>
      <h2>ASTRAL {v}{marker}</h2>
      <p>{escape(record["notes"])}</p>
      <p class="detail">{escape(record["compatibility"])}</p>
      <p class="links">{win}<a href="{release}ASTRAL-{v}-source.zip">Source ZIP</a><a href="{tag}">Release notes</a></p>
      <p class="detail">Windows SHA-256<code>{record["windows_sha256"]}</code>
      Source SHA-256<code>{record["source_sha256"]}</code></p>
    </article>""")
    header = html[html.index("<header>"):html.index("</header>") + len("</header>")]
    page = (static / "history.html.in").read_text(encoding="utf-8")
    return {"history.html": page.replace("@HEADER@", header).replace("@CARDS@", "\n".join(cards)).encode(),
            "history.css": (static / "history.css").read_bytes(),
            "history.json": (json.dumps(records, indent=2, ensure_ascii=False) + "\n").encode()}


def build_site(version, info, windows, source, docs):
    """No arbitrary source URLs, user configuration, local directories or review records."""
    version_tuple(version)
    require(info["status"] in (PUBLIC, PRIVATE), "Only unsigned kits are supported")
    require(0 < len(windows) <= 384 * 1024**2, "Invalid Windows ZIP size")
    assets = {WIN: windows, f"ASTRAL-{version}-source.zip": source}
    assets["SHA256SUMS.txt"] = checksums(assets)
    check_assets(version, assets)
    static = ROOT / "website"
    site = {key: (static / "1.1.2/public" / key).read_bytes() for key in STATIC}
    html = (static / "index.html.in").read_text(encoding="utf-8")
    label = "Version" if info["status"] == PUBLIC else "Private preview"
    require(html.count("@MIGRATION@") == 1 and html.index("@MIGRATION@") < html.index('class="download"'),
            "Show the migration warning above the Windows download")
    site["index.html"] = html.replace("@VERSION@", version).replace("@LABEL@", label).replace("@MIGRATION@", MIGRATION).encode()
    site.update(history_files(version, assets, site["index.html"].decode(), info["status"] == PUBLIC))
    headers = (static / "_headers.in").read_text(encoding="utf-8")
    downloads = {name: docs[name] for name in ("SETUP.txt", "VERIFICATION.txt", "WINDOWS-CONTENTS.sha256")}
    redirects = []
    for name, data in assets.items():
        if name == "SHA256SUMS.txt":
            continue
        local = f"ASTRAL-{version}-Windows.zip" if name == WIN else name
        downloads[local] = data
        # Keep large ZIPs on GitHub, with a stable versioned path on Pages.
        if len(data) > 24 * 1024**2:
            redirects.append(f"/{local} https://github.com/{REPO}/releases/download/v{version}/{name} 302\n")
        else:
            headers += f'/{local}\n  Content-Type: application/zip\n  Content-Disposition: attachment; filename="{local}"\n'
    site.update(downloads)
    site["SHA256SUMS.txt"] = checksums(downloads)
    for redirect in redirects:
        del site[redirect.split(" ")[0][1:]]
    if redirects:
        site["_redirects"] = "".join(redirects).encode()
    site["_headers"] = headers.encode()
    feed = {"schema": 1, "version": version, "size": len(windows), "sha256": digest(windows)}
    site[FEED] = (json.dumps(feed, separators=(",", ":")) + "\n").encode()
    return assets, site


def materialize(directory, files):
    directory.mkdir(parents=True, exist_ok=False)
    for name, data in files.items():
        path = directory / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)


def unchanged(directory, files):
    require({p.relative_to(directory).as_posix() for p in directory.rglob("*") if p.is_file()} == set(files),
            "Staging file set changed")
    for name, data in files.items():
        require((directory / name).read_bytes() == data, f"Staging file changed: {name}")


def stage(kit, output):
    require(not output.exists(), "Choose a new staging directory outside the repository")
    require(output.resolve() != ROOT and ROOT not in output.resolve().parents, "Stage outside the repository")
    revision = git("rev-parse", "HEAD")
    version = json.loads((ROOT / "launcher/source/package.json").read_bytes())["version"]
    version_tuple(version)
    subprocess.run([sys.executable, "-B", str(ROOT / "tools/verify_candidate.py"), str(kit),
                    "--git", str(ROOT)], check=True)
    sums = parse((kit / "SHA256SUMS.txt").read_bytes())
    def read(suffix):
        name = f"ASTRAL-{version}-{suffix}.zip"
        data = (kit / name).read_bytes()
        require(digest(data) == sums[name], f"Kit changed: {name}")
        return data
    windows, source = read("Windows"), read("source")
    with zipfile.ZipFile(io.BytesIO(windows)) as z:
        info = json.loads(z.read("BUILD-INFO.json"))
        docs = {name: z.read(name) for name in ("SETUP.txt", "VERIFICATION.txt")}
        docs["WINDOWS-CONTENTS.sha256"] = z.read("CONTENTS.sha256")
    require(info["source_commit"] == revision and info["version"] == version, "Use the exact reviewed checkout")
    assets, site = build_site(version, info, windows, source, docs)
    materialize(output / "github", assets)
    (output / "MIGRATION-NOTICE.md").write_bytes(NOTICE)
    materialize(output / "site", site)
    print(f'{info["status"]} · {revision}')
    print(site[FEED].decode().strip())
    return info, assets, site


def owner_binding(info, assets, site, notes):
    """Return immutable inputs only. A decision must come from the project owner."""
    require(info["version"] == "1.2.5", "Manual authorization is scoped to 1.2.5")
    return {"version": info["version"], "source_commit": info["source_commit"],
            "windows_sha256": digest(assets[WIN]), "notes_sha256": digest(notes),
            "source_sha256": digest(assets[f'ASTRAL-{info["version"]}-source.zip']),
            "site_manifest_sha256": digest(checksums(site))}


def authorize(info, assets, notes, review, *, owner_site=None):
    require(info["status"] == PUBLIC, "Only a public unsigned kit can be published")
    check_assets(info["version"], assets)
    check_notice(notes)
    if owner_site is None:
        require(review.get("decision") == "PASS" and review.get("daybreak_updater_review") == "PASS"
                and str(review.get("review_reference") or "").strip(), "External review evidence is required")
    else:
        binding = owner_binding(info, assets, owner_site, notes)
        require(review.get("owner_decision") == "APPROVE_PUBLIC_RELEASE"
                and review.get("scope") == "github-website-stable"
                and isinstance(review.get("approval_reference"), str) and review["approval_reference"].strip()
                and set(review) == set(binding) | {"owner_decision", "scope", "approval_reference"}
                and all(review.get(k) == v for k, v in binding.items()),
                "Explicit owner approval of this exact package, website, feed and notes is required")
    expected = {"version": info["version"], "source_commit": info["source_commit"],
                "windows_sha256": digest(assets[WIN]), "notes_sha256": digest(notes),
                "source_sha256": digest(assets[f'ASTRAL-{info["version"]}-source.zip'])}
    require(all(review.get(k) == v for k, v in expected.items()), "Review does not cover these exact bytes")
    for text in [notes, *((ROOT / name).read_bytes() for name in ("README.md", "SETUP.txt", "VERIFICATION.txt", "BUILD.md"))]:
        require(not re.search(rb"private review|private candidate|release on hold|do not publish|daybreak approved",
                              text, re.I), "Remove internal review language or unsupported claims and re-review")


def api(path):
    return json.loads(subprocess.check_output(["gh", "api", "--hostname", "github.com", f"repos/{REPO}/{path}"]))


def check_latest(version, revision, assets, notes):
    check_assets(version, assets)
    tag = f"v{version}"
    release = api("releases/latest")
    require(release["tag_name"] == tag and not release["draft"] and not release["prerelease"]
            and api(f"commits/{tag}")["sha"] == revision, "GitHub latest does not match the reviewed tag")
    check_asset_names(version, (item["name"] for item in release["assets"]))
    require(check_notice((release.get("body") or "").encode()) == check_notice(notes),
            "GitHub release notes differ from the reviewed text")
    for item in release["assets"]:
        name = item["name"]
        data = assets[name]
        require(item["state"] == "uploaded" and item["size"] == len(data)
                and item["digest"] == "sha256:" + digest(data)
                and item["browser_download_url"] == f"https://github.com/{REPO}/releases/download/{tag}/{name}",
                f"GitHub asset mismatch: {name}")


def publish_github(version, revision, assets, directory, notes):
    check_assets(version, assets)
    check_notice(notes)
    unchanged(directory, assets)
    tag = f"v{version}"
    latest = api("releases/latest")["tag_name"]
    if latest != tag:
        require(version_tuple(latest.removeprefix("v")) < version_tuple(version), "Refusing a downgrade")
        base = api("commits/main")["sha"]
        if base != revision:
            # Never push a private working branch or all its ancestors.
            require(git("rev-list", "--parents", "-n", "1", revision) == f"{revision} {base}",
                    "Prepare one reviewed commit directly on top of the public main branch")
            subprocess.run(["git", "push", f"https://github.com/{REPO}.git", f"{revision}:refs/heads/main"],
                           cwd=ROOT, check=True)
        unchanged(directory, assets)
        subprocess.run(["gh", "release", "create", tag, "--repo", f"github.com/{REPO}", "--target", revision,
                        "--title", f"ASTRAL Launcher {version}", "--latest", "--notes-file", "-",
                        *(str((directory / name).resolve()) for name in assets)], input=notes, check=True)
    check_latest(version, revision, assets, notes)


def deploy(directory, files, revision):
    unchanged(directory, files)
    subprocess.run([shutil.which("wrangler"), "pages", "deploy", str(directory.resolve()), f"--project-name={PROJECT}",
                    "--branch=main", f"--commit-hash={revision}"], check=True, cwd=ROOT)


def verify_web(path, data):
    url = SITE + ("" if path == "index.html" else path.removesuffix(".html"))
    # Pages edges can briefly serve the previous deployment. A retry must
    # still match the complete expected response, including ZIP contents.
    command = ["curl", "-q", "--fail", "--silent", "--show-error", "--proto", "=https",
                                        "--proto-redir", "=https", "--location", "--max-redirs", "3", "--max-time",
                                        "90", "--max-filesize", str(len(data) + 1), url]
    for delay in (0, 2, 4, 8, 12):
        if delay:
            time.sleep(delay)
        try:
            if subprocess.check_output(command) == data:
                return
        except subprocess.CalledProcessError as error:
            if error.returncode not in (18, 22, 28, 63):
                raise
    raise ValueError(f"Website mismatch: {path}")


def publish(info, assets, site, output, notes, review, *, owner=False):
    require(not git("status", "--porcelain", "--untracked-files=all")
            and git("rev-parse", "HEAD") == info["source_commit"], "Use a clean reviewed source checkout")
    authorize(info, assets, notes, review, owner_site=site if owner else None)
    require(all(shutil.which(tool) for tool in ("gh", "wrangler", "curl")), "Install gh, Wrangler and curl first")
    version, revision = info["version"], info["source_commit"]
    publish_github(version, revision, assets, output / "github", notes)
    before = {name: data for name, data in site.items() if name != FEED}
    materialize(output / "before-feed", before)
    deploy(output / "before-feed", before, revision)
    for name, data in before.items():
        if not name.startswith("_"):
            verify_web(name, data)
    for name, data in assets.items():
        local = f"ASTRAL-{version}-Windows.zip" if name == WIN else name
        if local not in before:
            verify_web(local, data)
    check_latest(version, revision, assets, notes)
    deploy(output / "site", site, revision)
    verify_web(FEED, site[FEED])
    verify_web(f"ASTRAL-{version}-Windows.zip", assets[WIN])
    check_latest(version, revision, assets, notes)
    print(f"Verified {SITE}{FEED} at {revision}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kit", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--publish", action="store_true")
    parser.add_argument("--notes", type=Path)
    decision = parser.add_mutually_exclusive_group()
    decision.add_argument("--review", type=Path)
    decision.add_argument("--owner-approval", type=Path, help="Explicit, version-scoped owner release decision")
    args = parser.parse_args()
    info, assets, site = stage(args.kit, args.output)
    if args.publish:
        record = args.review or args.owner_approval
        if not (args.notes and record):
            parser.error("--publish requires --notes and either --review or --owner-approval")
        publish(info, assets, site, args.output, args.notes.read_bytes(), json.loads(record.read_bytes()),
                owner=bool(args.owner_approval))
    else:
        print("Offline preview only. No files were published.")
