"""Offline, disposable checks. Never run a game. Use only a dedicated Wine QA prefix."""
import argparse
from pathlib import Path
import os
import shutil
import subprocess
import sys
import tempfile
from unittest.mock import patch

sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from test_stories import configure, seed, MACHINE
from astral import core, engines, hardware, payload, proton, saves, stories


def invoke(job, args):
    # Reject calls that could run gameplay even if the engine command changes.
    if job.argv[0] == "/bin/bash":
        assert args[:2]==["/bin/bash","linux/run.sh"]
        assert args[2:] == ["--config"] or args[2]=="--print-env"
    else:
        assert "--dry-run" in args and args[1]=="run"
    result=subprocess.run(args,env=job.env,cwd=job.cwd,stdin=subprocess.DEVNULL,
                          timeout=150,capture_output=True,text=True)
    logs=result.stdout+result.stderr
    if result.returncode:
        print(logs[-2000:])
    assert result.returncode==0,result.returncode
    return logs.replace("\\","/")


def check(plan, paths, engine):
    target=plan.save_data
    assert target and target.is_dir()
    if engine=="vodka":
        output=invoke(plan,[*plan.argv[:2],"--print-env",*plan.argv[2:]])
        assert f"LARP_DATA_DIR=Z:{target}\n" in output and f"LARP_CACHE_DIR=Z:{paths.cache}/vodka\n" in output
    else:
        output=invoke(plan,plan.argv+["--dry-run"])
        assert str(target) in output and "1002:7550" in output and "run.precompile" in output
        assert "display.upscaler" in output and str(paths.cache/"pengvin/pipelines") in output
        assert f"paths.saves={target}" in plan.argv
    return target


def run(root, args):
    paths,cfg,book=configure(root)
    runtime=payload.vodka(paths)
    assert core.digest(args.compiler)==payload.COMPILER
    shutil.copyfile(args.compiler,runtime/"d3dcompiler_47.dll")
    assert payload.vodka(paths)==runtime
    # The upstream wrapper checks a Wine prefix and the exact runtime files
    # before printing the resolved Windows paths. Only the disposable copy is used.
    prefix=Path(cfg["prefix"])
    assert args.qa_prefix.is_dir() and args.qa_prefix.resolve()!=Path.home()/".wine"
    assert (args.qa_prefix/"dosdevices/z:").resolve()==Path("/")
    shutil.copytree(args.qa_prefix,prefix,symlinks=True)
    assert not (prefix/"drive_c").is_symlink()
    # For --print-env only. No automatic Proton setup or downloads.
    umu,ge=proton.checked(args.managed)
    manager=proton.location(paths)
    for program in (umu/"umu-run",ge/"proton"):
        target=manager/program.relative_to(args.managed)
        core.private(target.parent)
        shutil.copy2(program,target)
    assert proton.ready(paths)
    original=saves.inspect(book.main.root)
    slot=book.catalog(original).main[1]
    cfg.update(engine="vodka",wine=str(args.wine),fps="40",quality="balanced")
    with paths.exclusive(), patch.object(hardware,"probe",return_value=MACHINE):
        book.select(slot.key)
        with engines.plan(paths,cfg,"play") as job:
            first=check(job,paths,"vodka")
            assert job.env["WINEPREFIX"]==str(prefix)
            assert job.env["LARP_FRAME_RATE"]=="40"
            # Actual VODKA engine under an isolated Wine copy, config command
            # only. The synthetic game directory is never passed to the engine.
            if args.config:
                job.env.update(WINEDEBUG="-all",WINEDLLOVERRIDES="mscoree,mshtml=")
                response=invoke(job,job.argv[:2]+["--config"])
                assert "data_dir" in response and str(first) in response
                assert "cache_dir" in response and str(paths.cache/"vodka") in response
                print("PASS VODKA config-only execution under Wine, exact isolated data and cache",flush=True)
        with engines.plan(paths,cfg|dict(runner="managed"),"play") as job:
            second=check(job,paths,"vodka")
            assert job.env["PROTONPATH"]==str(manager/proton.GE)
            assert job.env["WINEPREFIX"]!=str(prefix)
        print("PASS Wine and managed Proton wrapper mappings, independent prefixes",flush=True)
        with engines.plan(paths,cfg|dict(engine="pengvin"),"play") as job:
            third=check(job,paths,"pengvin")
        assert len({first,second,third})==3
        expected={"Player","SettingsProfileSettings",slot.name}
        for selected in (first,second,third):
            contents=saves.inspect(selected/saves.TITLE/"saves")
            assert {n for n,_,_ in contents.slots}==expected
            assert all(original.files.get(n)==sha for n,sha in contents.files.items())
        book.select("prologue")
        with engines.plan(paths,cfg|dict(engine="pengvin"),"play") as job:
            empty=check(job,paths,"pengvin")
        folder=empty/saves.TITLE/"saves"
        assert not list(folder.iterdir())
        seed(folder,15,"Night ride",pg=True)
        with engines.plan(paths,cfg,"play") as job:
            assert check(job,paths,"vodka")==empty
        assert len(book.story(empty.parent.name)[1].history_list())==1
        assert not book.main.history_list()
        book.select("latest")
        with engines.plan(paths,cfg|dict(engine="pengvin"),"play") as job:
            assert check(job,paths,"pengvin")==paths.shared
        assert len(book.main.history_list())==1 and saves.inspect(book.main.root).key==original.key
        print("PASS native PengVIn dry-run, same pinned data, new Prologue, cross-engine continuation and main return",flush=True)


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler",type=Path,required=True)
    parser.add_argument("--managed",type=Path,required=True)
    parser.add_argument("--qa-prefix",type=Path,required=True)
    parser.add_argument("--wine",type=Path,required=True)
    parser.add_argument("--config",action="store_true",
                        help="Also run Wine in config mode. Use a short local TMPDIR such as /tmp.")
    args=parser.parse_args()
    if not __debug__ or os.geteuid()==0 or any(not p.is_absolute() for p in
                                                [args.compiler,args.managed,args.qa_prefix,args.wine]):
        raise SystemExit("Use an unprivileged test account, absolute paths and assertions enabled.")
    with tempfile.TemporaryDirectory(prefix="ASTRAL runner checks ") as d:
        root=Path(d)
        env={"HOME":str(root),**{"XDG_"+n+"_HOME":str(core.private(root/n.lower()))
             for n in ("CACHE","CONFIG","STATE","DATA")}}
        with patch.dict(os.environ,env):
            run(root,args)
