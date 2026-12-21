"""Rebuild the test-only PengVIn loader and run native trainer checks offline.

Run as a non-root user with cargo 1.100.1, the locked crate dependencies fetched
and a new temporary source directory. An explicit cargo target dir can be reused.
No GPU, title, personal data or authorized signing material is needed.
"""
from pathlib import Path
import os
import subprocess
import sys
import tempfile

ROOT=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT))
from astral import REVISION,mods,core,payload

def run(source):
    if os.geteuid()==0:raise SystemExit("Use an unprivileged QA account.")
    tar=source/"pengvin-src.tar"
    if core.digest(tar)!="5483fcc255946c151b60008739d5fef8101c0136682247f8966d51fab46e0330":
        raise SystemExit("Unexpected source tar.")
    payload.verify_all()
    if core.digest(ROOT/"payload/pengvin/Astral/libastral.so")!="9acbb00bc904654b5638f515f6448734c9b9d4cdb31a19e3c122af66858c7103":
        raise SystemExit("Only the intended Linux trainer is accepted.")
    with tempfile.TemporaryDirectory(prefix="astral-test-") as d:
        root=Path(d)
        src=root/"pengvin"
        src.mkdir()
        subprocess.run(["tar","-xf",tar,"-C",src],check=True)
        (src/".snapshot").write_text(REVISION)
        target=Path(os.getenv("CARGO_TARGET_DIR",str(root/"target"))).resolve()
        work=src/"crates/pengvin-loader/src/mods"
        for file,case in (("mod.rs","offline_host.rs"),("draw2d/tests.rs","host_surface.rs")):
            with (work/file).open("ab") as f:
                f.write(b"\n"+(ROOT/"tests"/case).read_bytes())
        paths=core.Paths(*(root/x for x in ("cfg","data","cache","state"))).init()
        for case in ("astral_offline_host","astral_fixture_surface"):
            folder=core.private(root/case)
            mods.trainer_into(paths,"pengvin",folder)
            core.atomic(folder/".pengvin/state.toml",b'[enabled]\n"Astral" = true\n')
            env={**os.environ,"CARGO_TARGET_DIR":str(target),"ASTRAL_TEST_FOLDER":str(folder),
                 "CARGO_NET_OFFLINE":"true",
                 "RUSTFLAGS":os.environ.get("RUSTFLAGS","-C target-cpu=x86-64-v3 -C linker=gcc")}
            result=subprocess.run(["cargo","test","--locked","--offline","--no-default-features","-p","pengvin-loader",
                         "--lib",case,"-j","4","--","--nocapture"],cwd=src,env=env,stdout=subprocess.PIPE,text=True,check=True)
            if "1 passed; 0 failed" not in result.stdout:raise RuntimeError(result.stdout)
            print(result.stdout.strip())

if __name__=="__main__":
    run(Path(sys.argv[1]).resolve())
