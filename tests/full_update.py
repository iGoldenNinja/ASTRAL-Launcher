"""Offline end-to-end test using an exact portable package in a temporary profile.

Run via xvfb-run from sources with the tools/package.py output directory as argv[1].
The older version and release endpoints are fixtures. A disposable verifier key is
used only within this test's call to OpenSSL. The package bytes, tree check, app
public key, self-test and install/rollback code stay intact. Nothing is published.
"""
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import traceback
from contextlib import ExitStack
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from astral import VERSION,core,channel as c,install,hardware,window as ui,saves,presence
from test_updates import kg,metadata,signed
from test_runtime import slot


def await_gui(ok,limit=180):
    end=time.monotonic()+limit
    while time.monotonic()<end:
        while ui.Gtk.events_pending():
            ui.Gtk.main_iteration_do(False)
        if errors: raise errors[0]
        if ok(): return
        time.sleep(.02)
    raise AssertionError("Timed out waiting for desktop transition")


def watch(*args):
    errors.append(args[1])
    traceback.print_exception(*args)


def test(pack,tmp):
    original_install=install.stage
    original_scan=c.scan
    original_sign=c._signature
    work=core.Paths(*(tmp/k for k in ("config","data","cache","state"))).init()
    vault=saves.Vault(work)
    core.save(work,core.DEFAULTS|dict(auto_checks=True,hint_seen=True,trainer=True,fps="40"))
    presence.Controller(work).set_enabled(True)
    slot(vault.root,n=12)
    core.atomic(work.data/"library"/"marker",b"mod data")
    core.atomic(work.cache/"pipeline",b"kept")
    progress=core.inventory(vault.root)
    original_cfg=core.read_bytes(work.prefs)
    info=core.parse_json((pack/"unsigned-request.json").read_bytes())
    archive=pack/c.name(VERSION)
    assert info["version"]==VERSION and core.digest(archive)==info["sha256"]
    key,pub=kg(tmp)
    notice=signed(tmp,key,info)
    try: c.decode(notice)
    except core.Problem: pass
    else: raise AssertionError("A QA signature cannot pass the production check")

    def verify(message,signature):
        with patch.object(c,"KEY_HASH",core.digest(pub)),patch.object(c,"PUB",pub):
            original_sign(message,signature)

    calls=[]
    pkg_url=c.site_url(VERSION)
    def get(url,limit=core.MIB,out=None,report=None):
        calls.append(url)
        if url==c.FEED: return notice
        if url==c.UPSTREAM:
            return json.dumps(dict(tag_name="v"+c.VODKA,draft=False,prerelease=False,assets=[])).encode()
        if url.endswith("/remotes/"+c.DELEGATE):
            return json.dumps(dict(id=c.DELEGATE,heads={"main":c.REVISION},refs={"refs/heads/main":c.REVISION},delegate=True)).encode()
        if url==c.API+c.PROJECT+"/releases/tags/linux-v"+VERSION:
            return json.dumps(metadata(info)).encode()
        if url==pkg_url and out and limit==archive.stat().st_size:
            report("Local mirror · original portable archive")
            with archive.open("rb") as f: shutil.copyfileobj(f,out,512*1024)
            return limit
        raise AssertionError(url)

    def approve(*args):
        confirms.append(args)
        return allow

    with ExitStack() as stack:
        for module in (install,c,ui):
            stack.enter_context(patch.object(module,"VERSION","1.2.0"))
        stack.enter_context(patch.object(c,"_signature",verify))
        stack.enter_context(patch.object(c,"scan",lambda:original_scan(get)))
        stack.enter_context(patch.object(install,"stage",
            lambda p,msg,r: original_install(p,msg,r,get)))
        stack.enter_context(patch.object(hardware,"probe",return_value=hardware.Machine("QA",True,12,32,())))
        fd=stack.enter_context(work.exclusive())
        win=ui.Window(work,fd)
        stack.callback(win.destroy)
        confirms=[]
        win.confirm=approve
        await_gui(lambda:win.candidate and not win.fetching and not win.probing)
        assert calls.count(c.FEED)==1 and pkg_url not in calls
        assert core.read_bytes(work.state/"pending.json")==notice
        win.show_page("Updates")
        allow=False
        win.update_prompt()
        assert len(confirms)==1 and not win.busy and pkg_url not in calls
        assert not (work.data/"active.json").exists() and not vault.history_list()
        win.start_checks()
        assert calls.count(c.FEED)==1 and not win.fetching
        print("PASS opt-in startup, one check, notification, decline and cached reminder without a package fetch")
        allow=True
        win.update_prompt()
        assert win.busy
        await_gui(lambda:not win.busy)
        assert calls.count(pkg_url)==1 and len(confirms)==2
        selected=install.selected(work)
        assert selected==install.entry(work,VERSION)
        assert presence.Controller(work).status()=="ready"
        assert not (work.state/"pending.json").exists()
        assert len(vault.history_list())==1
        assert core.inventory(selected)==core.parse_json((pack/"files.json").read_bytes())
        result=subprocess.check_output([str(selected/"ASTRAL.sh"),"--original","--version"],text=True)
        assert VERSION in result
        print("PASS verified package, exact installed tree, self-test, selected",result.strip(),info["sha256"])
        win.rollback()
        await_gui(lambda:not win.busy)
        assert len(confirms)==3 and not install.selected(work)
        assert presence.Controller(work).status()=="ready"
        assert selected.exists() and len(vault.history_list())==1
        assert core.inventory(vault.root)==progress and core.read_bytes(work.prefs)==original_cfg
        assert (work.data/"library"/"marker").read_bytes()==b"mod data"
        assert (work.cache/"pipeline").read_bytes()==b"kept"
        print("PASS rollback, previous copy, verified backup, progress, settings, Discord consent, mods and cache retained")
    try:c.decode(notice)
    except core.Problem:print("PASS production verifier rejects QA notice")
    else:raise AssertionError("Leaked test key")


if __name__=="__main__":
    assert os.geteuid()!=0 and os.getenv("DISPLAY") not in (None,"",":0")
    errors=[]
    sys.excepthook=watch
    ui.GLib.set_prgname("ASTRAL")
    ui.GLib.set_application_name("ASTRAL")
    ui.font()
    with tempfile.TemporaryDirectory(prefix="offline release QA ") as folder:
        test(Path(sys.argv[1]).resolve(),Path(folder))
