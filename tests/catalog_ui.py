"""Exercise catalogue UI with a disposable profile, no network, and local package fixtures."""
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
from astral import window as ui,core,hardware,channel,mods,engines,catalog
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
    with paths.exclusive() as fd,patch.object(catalog,"_display_check",return_value=True),patch.object(channel,"scan",side_effect=AssertionError("No consent")),\
            patch.object(hardware,"probe",return_value=machine(nv,amd)),patch.object(engines,"plan") as game:
        win=ui.Window(paths,fd)
        drain(.35)
        size=win.get_size()
        assert set(k for k in core.ENGINES)=={"vodka","pengvin"}
        assert not win.machine.reason("pengvin")
        assert win.machine.choose("pengvin")==amd
        win.nav["Mods"].clicked();drain()
        assert win.engine=="vodka"
        assert "homestead-download" in win.widgets and "random-weather-download" not in win.widgets
        assert "random-weather-toggle" not in win.widgets
        with patch.object(win,"confirm",return_value=False),patch.object(catalog,"download") as transfer:
            win.widgets["homestead-download"].clicked();drain()
            assert not transfer.called and not win.busy
        win.widgets["pengvin"].clicked();drain()
        assert "homestead-download" in win.widgets and "random-weather-download" in win.widgets
        def idle():
            limit=time.monotonic()+20
            while win.busy and time.monotonic()<limit:
                drain()
            assert not win.busy and not errors
        for key in ["random-weather","homestead"]:
            assert not catalog.selected(paths,"pengvin",key)
            def fixture(target,engine,request,progress):
                assert (engine,request)==("pengvin",key)
                with catalog.package(target,engine,key).open("xb") as stream:
                    stream.truncate(catalog.offer(engine,key).size)
                return "Fixture"
            with patch.object(win,"confirm",return_value=True),patch.object(catalog,"download",side_effect=fixture):
                win.widgets[key+"-download"].clicked();idle()
                assert not catalog.selected(paths,"pengvin",key)
            assert key+"-toggle" in win.widgets
            with patch.object(win,"confirm",return_value=False):
                win.widgets[key+"-toggle"].clicked();drain()
                assert not catalog.selected(paths,"pengvin",key)
            with patch.object(win,"confirm",return_value=True),patch.object(catalog,"read_package"):
                win.widgets[key+"-toggle"].clicked();idle()
            assert catalog.selected(paths,"pengvin",key)
            assert not win.cfg["trainer"] and not catalog.selected(paths,"vodka","homestead")
            win.widgets["vodka"].clicked();drain()
            assert "homestead-download" in win.widgets
            assert not any("random-weather" in k for k in win.widgets)
            assert win.get_size()==size
            win.widgets["pengvin"].clicked();drain()
            assert catalog.selected(paths,"pengvin",key)
            win.widgets[key+"-toggle"].clicked();idle()
            assert not catalog.selected(paths,"pengvin",key)
            assert win.get_size()==size
        assert not game.called and not channel.scan.called
        win.destroy();drain()
        assert not errors
        print("PASS GTK controls, both consent cancellations, activation, suspension by engine, disable, no trainer change")
