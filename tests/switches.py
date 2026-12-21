"""Soak test for the actual launcher UI, on a temporary desktop and profile."""
from pathlib import Path
import gc
import os
import sys
import time
import traceback
import tempfile
from unittest.mock import patch

root=Path(sys.argv[1]).resolve() if sys.argv[1:] else Path(__file__).resolve().parents[1]
sys.path.insert(0,str(root))
from astral import window as ui,core,hardware,channel,mods,engines
from gi.repository import GLib,Gtk

assert os.geteuid()!=0 and os.getenv("DISPLAY") not in (None,"",":0")
errors=[]
def handle(*args):
    errors.append(args[1])
    traceback.print_exception(*args)
sys.excepthook=handle

def drain(s=.032):
    until=time.monotonic()+s
    while time.monotonic()<until:
        while Gtk.events_pending():Gtk.main_iteration_do(False)
        if errors:raise errors[0]
        time.sleep(.002)


def memory():
    gc.collect()
    return int(Path("/proc/self/statm").read_text().split()[1])*os.sysconf("SC_PAGE_SIZE")/core.MIB

GLib.set_prgname("ASTRAL")
GLib.set_application_name("ASTRAL")
ui.font()
amd=hardware.GPU("Radeon RX 9070 XT",0x1002,0x7550,"1.4",True)
nv=hardware.GPU("GeForce RTX 5080",0x10de,0x2c02,"1.4",True)
def machine(*devices):
    return hardware.Machine("GPU fixture",True,12,32,tuple(devices))
with tempfile.TemporaryDirectory(prefix="Tést profile ") as d:
    paths=core.Paths(*(Path(d)/p for p in ("cfg","data","cache","state"))).init()
    core.save(paths,core.DEFAULTS|dict(hint_seen=True,resolution="2560x1440",fps="40",workers=1))
    with paths.exclusive() as fd,patch.object(channel,"scan",side_effect=AssertionError("No consent")),\
            patch.object(hardware,"probe",return_value=machine(nv,amd)),patch.object(engines,"plan") as game:
        win=ui.Window(paths,fd)
        drain(.35)
        size=win.get_size()
        assert set(k for k in core.ENGINES)=={"vodka","pengvin"}
        assert not win.machine.reason("pengvin")
        assert win.machine.choose("pengvin")==amd
        n=0
        reads=[]
        for cycle in range(12):
            for tab in ("Home","Settings","Mods"):
                win.nav[tab].clicked();drain()
                for _ in range(4):
                    for key in ("pengvin","vodka"):
                        old=win.engine
                        win.widgets[key].clicked()
                        drain()
                        assert win.get_mapped() and win.get_size()==size
                        assert win.engine==key and old!=key
                        saved=core.load(paths)
                        assert saved==win.cfg and saved["fps"]=="40" and saved["workers"]==1
                        assert not saved["trainer"] and saved["resolution"]=="2560x1440"
                        n+=1
            win.theme_toggle.clicked()
            for page in ("Saves","Updates","Home"):
                win.nav[page].clicked();drain();assert win.page==page
            reads.append(memory())
            print("Transitions",n,"RSS MiB",round(reads[-1],1),flush=True)
        win.machine=machine(nv);win.redraw();drain()
        assert not win.widgets["pengvin"].get_sensitive()
        win.choose_engine("pengvin")
        assert win.engine=="vodka"
        assert not game.called and not channel.scan.called
        assert len(win.body.get_children())==1
        assert max(reads[2:])-min(reads[2:])<90,reads
        win.destroy()
        drain()
        assert not errors
        print("PASS",n,"engine changes, 12 theme changes, persistent state, stable outer size, no launches or downloads",root)
