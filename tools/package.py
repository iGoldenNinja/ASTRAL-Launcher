"""Create a deterministic local portable release, an unsigned feed request and an optional Debian installer."""
import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile

sys.dont_write_bytecode=True
SOURCE=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(SOURCE))
from astral import VERSION, PENGVIN, VODKA, REVISION, payload, core, install, channel

EPOCH=1797859200


def collect():
    payload.verify_all()
    core.require(core.digest(channel.PUB)==channel.KEY_HASH,"Wrong public update key.")
    paths = [SOURCE/f for f in sorted(install.FILES) if "/" not in f]
    for d in sorted(install.DIRECTORIES):
        paths.extend(p for p in sorted((SOURCE/d).rglob("*")) if p.is_file()
                     and "__pycache__" not in p.parts and p.suffix not in {".pyc",".pyo"})
    result={}
    for p in paths:
        name=p.relative_to(SOURCE).as_posix()
        core.require(p.resolve()==p and install.allowed(name), "Unexpected packaging path "+name)
        if name.startswith("astral/"):
            core.require(name=="astral/release.pub" or p.suffix==".py","Unexpected app module.")
        if name.startswith("assets/"):
            core.require(name in payload.PINS,"Extra artwork.")
        if name.startswith("notices/"):
            core.require(p.suffix in ("",".txt",".md"),"Unexpected notice type.")
        result[name]=core.digest(p)
    core.require(install.FILES<=result.keys(),"Incomplete Linux application.")
    return dict(sorted(result.items()))


def portable(target, files):
    with target.open("xb") as raw, gzip.GzipFile(filename="",mode="wb",fileobj=raw,mtime=0,compresslevel=6) as compressed:
        with tarfile.open(fileobj=compressed,mode="w|",format=tarfile.PAX_FORMAT) as out:
            for key in files:
                src=SOURCE/key
                info=tarfile.TarInfo("ASTRAL/"+key)
                info.mode=0o755 if key in install.PROGRAMS else 0o644
                info.mtime=EPOCH
                info.size=src.stat().st_size
                with src.open("rb") as f:
                    out.addfile(info,f)


def record(pkg,files):
    return dict(format=1, channel=channel.CHANNEL,version=VERSION,size=pkg.stat().st_size,sha256=core.digest(pkg),
                vodka=VODKA,pengvin=PENGVIN,pengvin_revision=REVISION,tree=install.tree_id(files),
                notes=["Saves defaults to Latest. Confirm a fresh Prologue or pin a slot to start a new copy every Play. Choose Continue latest to keep that progress. Check the mission in game before saving.",
                       "Optional Discord activity is off by default. Use the Discord icon to share the title, logo and elapsed time while playing.",
                       "Updates now lists supported mods. Review each download and watch its progress through verification.",
                       "Future launcher packages use the ASTRAL website with a GitHub fallback. Both engines and the trainer are unchanged."])


def deb(target,archive):
    with tempfile.TemporaryDirectory(dir=target.parent,prefix=".deb-") as tmp:
        staging=Path(tmp)
        app=staging/"opt/astral-linux"
        app.mkdir(parents=True)
        install.unpack(archive,app)
        def write(name, text):
            f=staging/name
            f.parent.mkdir(parents=True, exist_ok=True)
            f.write_text(text,encoding="utf8")
        size=sum(f.stat().st_size for f in app.rglob("*") if f.is_file())
        write("DEBIAN/control", f"""Package: astral-launcher-linux
Version: {VERSION}-1
Architecture: amd64
Section: games
Priority: optional
Maintainer: ASTRAL Project <105272445+iGoldenNinja@users.noreply.github.com>
Installed-Size: {(size+1023)//1024}
Depends: python3 (>= 3.11), python3-gi, python3-gi-cairo, python3-cairo, gir1.2-gtk-3.0, librsvg2-common, libfontconfig1, libgcc-s1, libstdc++6 (>= 13), libc6 (>= 2.39), libvulkan1, vulkan-tools, openssl (>= 3), ca-certificates, bash, util-linux, coreutils, curl, cabextract, adwaita-icon-theme, fonts-dejavu-core, libelf1t64 | libelf1, libxcb-dri3-0, libwayland-client0, zlib1g, libzstd1, libxcb1, libx11-xcb1, libxcb-present0, libxcb-xfixes0, libxcb-sync1, libxcb-randr0, libxcb-shm0, libxshmfence1, libexpat1
Recommends: xdg-utils
Description: ASTRAL Linux game launcher with VODKA Experimental and PengVIn
 Launch either engine with shared settings, a local save library, backups,
 optional mods and user-approved updates. Requires your own game files.
""")
        write("usr/share/applications/dev.astral.Linux.desktop","""[Desktop Entry]
Type=Application
Name=ASTRAL
GenericName=Linux Game Launcher
Comment=Choose an engine and manage your local game library
Exec=/opt/astral-linux/ASTRAL.sh
Icon=/opt/astral-linux/assets/horizon-star.svg
Terminal=false
Categories=Game;
StartupWMClass=ASTRAL
""")
        write("usr/share/doc/astral-launcher-linux/copyright",(SOURCE/"LICENSE").read_text())
        for f in [staging,*staging.rglob("*")]:
            f.chmod(0o755 if f.is_dir() or f.relative_to(staging).as_posix() in ("opt/astral-linux/ASTRAL.sh","opt/astral-linux/payload/pengvin/pengvin") else 0o644)
            os.utime(f,(EPOCH,EPOCH))
        subprocess.run(["dpkg-deb","--root-owner-group","--threads-max=2","-Zgzip","-z6","--build",staging,target],
                       check=True,env={**os.environ,"SOURCE_DATE_EPOCH":str(EPOCH)})


if __name__=="__main__":
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument("out",type=Path)
    ap.add_argument("--deb",action="store_true")
    opt=ap.parse_args()
    out=opt.out.resolve()
    if out.is_relative_to(SOURCE):
        raise SystemExit("Choose a new output folder outside the source tree.")
    out.mkdir(parents=True,exist_ok=False)
    files=collect()
    pkg=out/channel.name(VERSION)
    portable(pkg,files)
    info=record(pkg,files)
    core.write_json(out/"unsigned-request.json",info)
    core.write_json(out/"files.json",files)
    packages=[pkg]
    if opt.deb:
        installer=out/f"astral-launcher-linux_{VERSION}-1_amd64.deb"
        deb(installer,pkg)
        packages.append(installer)
    lines=[core.digest(f)+"  "+f.name for f in packages]
    (out/"SHA256SUMS").write_text("\n".join(lines)+"\n")
    print(*lines,sep="\n")
    print(f"Packaged {len(files)} files. No signing or publication performed.")
