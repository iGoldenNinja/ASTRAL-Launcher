"""Dry run of actual Linux engine CLIs. Use a dedicated setup profile with no saves.
Pass the integration profile root where config, data root, cache root and state exist.
Requires VODKA managed Proton, its compiler and local PengVIn RADV already prepared.
"""
from pathlib import Path
import os
import sys
import subprocess
import tempfile
from unittest.mock import patch
sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from astral import core,engines,payload,preflight,hardware,proton

root=Path(sys.argv[1]).resolve()
assert os.geteuid()!=0 and root.is_dir()
p=core.Paths(*(root/k for k in ["config","data root","cache root","state"])).init()
assert preflight.radv_ready(p) and proton.ready(p)
assert not (p.shared/"7952987A/saves").exists()
gpu=hardware.GPU("RDNA 4 setup fixture",0x1002,0x7550,"1.4",True)
host=hardware.Machine("QA",True,12,32,(gpu,))
checked=0

def dry(job,pg):
    if pg:
        # --help returns before attempting shader preparation.
        assert "--dry-run" in job.argv or "--help" in job.argv
    else:
        assert "--print-env" in job.argv
    proc=subprocess.run(job.argv,env=job.env,cwd=job.cwd,timeout=60,capture_output=True,text=True)
    if proc.returncode:
        print(job.argv,proc.stdout[-430:],proc.stderr[-530:])
        raise RuntimeError("Upstream declined launch parameters")
    return proc.stdout+proc.stderr

with tempfile.TemporaryDirectory(prefix="Sample Game ") as folder,p.exclusive() as fd:
    game=core.private(Path(folder)/"game")
    for name in (core.GAME_EXE,"shaders.rpf","appdata0.rpf",*core.PG_LIBS):
        (game/name).write_bytes(b"Fixture, no title")
    cases=core.CHOICES
    for engine in ("pengvin","vodka"):
        pg=engine=="pengvin"
        for i in range(12):
            get=lambda k: cases[k][i%len(cases[k])]
            cfg=core.DEFAULTS|dict(engine=engine,game=str(game),resolution=get("resolution"),
                fps=get("fps"),quality=get("quality"),hud=bool(i%2),vsync=bool(i%2),fullscreen=bool(i%3),
                vodka_scale=get("vodka_scale"),pengvin_scale=get("pengvin_scale"),
                precompile=get("precompile"),preparation=get("preparation"),workers=2)
            with patch.object(hardware,"probe",return_value=host):
                with engines.plan(p,cfg,"check") as j:
                    response=dry(j,pg)
                    if pg:
                        assert str(p.shared) in response
                        assert "1002:7550" in response
                        assert "run.precompile" in response
                        assert 'display.upscaler = "'+get("pengvin_scale")+'"' in response
                    else:
                        assert str(p.shared) in response.replace("\\","/")
                        assert j.env.get("LARP_NO_MODS")=="1"
                with engines.plan(p,cfg,"prepare") as j:
                    if len(core.cpus())>2: assert "--cpu-list" in j.argv
                    if pg:
                        j.argv.append("--help")
                        assert "--first-uses" in dry(j,pg)
                    else:
                        j.argv.insert(j.argv.index("linux/run.sh")+1,"--print-env")
                        assert "prepare" in dry(j,pg)
                checked+=2
        print("PASS",engine,"12 settings preflights, 12 preparation argument checks")
print("PASS",checked,"actual CLI parameter checks. No title or shader execution.")
