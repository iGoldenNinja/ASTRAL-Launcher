"""Run in Xvfb. Synthetic adapters and profiles are restricted to this test."""
import sys, os, tempfile, time, traceback
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from astral.window import *


def drain(delay=.065):
    end=time.monotonic()+delay
    while time.monotonic()<end:
        while Gtk.events_pending():
            Gtk.main_iteration_do(False)
        time.sleep(.005)


def picture(w,dest):
    drain(.2)
    win=w.get_window()
    width,height=win.get_width(),win.get_height()
    pb=Gdk.pixbuf_get_from_window(win,0,0,width,height)
    pb.savev(str(dest),"png",[],[])
    print(dest.name,width,height,flush=True)


def screen_suite(dest):
    GLib.set_prgname("ASTRAL")
    GLib.set_application_name("ASTRAL")
    font()
    errors=[]
    def handle(*args):
        errors.append(args[1])
        traceback.print_exception(*args)
    sys.excepthook=handle
    amd=hardware.GPU("Radeon RX 9070 XT",4098,0x7550,"1.4",True)
    nv=hardware.GPU("GeForce RTX 5080",4318,0x2c02,"1.4",True)
    def sample(gpu):
        return hardware.Machine("Example CPU",True,len(core.cpus()),32,(gpu,))
    with tempfile.TemporaryDirectory(prefix="astral-windows-") as d:
        paths=core.Paths(*(Path(d)/n for n in ("config","data","cache","state"))).init()
        game=core.private(Path(d)/"Example Title"/"game")
        for f in [core.GAME_EXE,"shaders.rpf","appdata0.rpf",*core.PG_LIBS]:
            (game/f).write_text("UI fixture. Not executable.")
        with paths.exclusive() as lock,patch.object(hardware,"probe",return_value=sample(nv)):
            win=Window(paths,lock)
            drain(.45)
            assert win.pop is not None and core.load(paths)["hint_seen"] and not core.load(paths)["trainer"]
            win.pop.popdown()
            win.pop=None
            assert not win.widgets["pengvin"].get_sensitive()
            picture(win,dest/"nvidia-night.png")
            win.theme_toggle.clicked()
            picture(win,dest/"nvidia-day.png")
            assert core.load(paths)["theme"]=="day"
            win.theme_toggle.clicked()
            win.widgets["main"].clicked()
            assert win.page=="Settings"
            assert not win.widgets["runtime"].get_sensitive()
            with patch.object(engines,"compiler_ready",return_value=True),patch.object(engines,"runner_problem",return_value=""):
                win.redraw()
                assert win.widgets["runtime"].get_sensitive()
            win.redraw()
            picture(win,dest/"setup.png")
            win.widgets["runner"].set_active_id("wine")
            drain()
            assert win.cfg["runner"]=="wine"
            win.widgets["sub1"].clicked()
            win.widgets["resolution"].set_active_id("2560x1440")
            win.widgets["fps"].set_active_id("40")
            win.widgets["vsync"].set_active(True)
            win.widgets["hud"].set_active(True)
            picture(win,dest/"picture.png")
            win.widgets["sub2"].clicked()
            win.widgets["workers"].set_value(4)
            assert core.load(paths)["workers"]==4 or len(core.cpus())<=4
            picture(win,dest/"shaders.png")
            win.widgets["sub3"].clicked()
            picture(win,dest/"system.png")
            win.change("game",str(game))
            win.nav["Home"].clicked()
            win.machine=sample(amd)
            win.redraw()
            assert win.widgets["pengvin"].get_sensitive()
            win.widgets["pengvin"].clicked()
            assert win.engine=="pengvin" and win.cfg["fps"]=="40"
            picture(win,dest/"amd-night.png")
            win.nav["Mods"].clicked()
            with patch.object(win,"confirm",return_value=False):
                win.widgets["trainer"].clicked()
            assert not core.load(paths)["trainer"]
            with patch.object(win,"confirm",return_value=True):
                win.widgets["trainer"].clicked()
            assert core.load(paths)["trainer"]
            win.dismiss()
            picture(win,dest/"mods.png")
            win.widgets["vodka"].clicked()
            assert win.cfg["trainer"]
            win.widgets["trainer"].clicked()
            assert not core.load(paths)["trainer"]
            win.dismiss()
            import threading
            started=threading.Event()
            release=threading.Event()
            def delayed(*args):
                started.set()
                if not release.wait(4):
                    errors.append(AssertionError("save read blocked the UI"))
                raise core.Problem("old page")
            with patch.object(saves,"inspect",side_effect=delayed):
                win.nav["Saves"].clicked()
                assert started.wait(2)
                win.nav["Updates"].clicked()
                assert win.page=="Updates"
                release.set()
            drain()
            assert win.page=="Updates" and "save_view" not in win.widgets
            win.nav["Saves"].clicked()
            picture(win,dest/"saves.png")
            win.nav["Updates"].clicked()
            picture(win,dest/"updates.png")
            win.resize(910,534)
            win.nav["Home"].clicked()
            win.change("game","")
            win.redraw()
            picture(win,dest/"small.png")
            for page in PAGES:
                win.nav[page].clicked()
                drain(.08)
                print("Minimum",page,win.get_size(),flush=True)
            win.destroy()
            drain()
            again=Window(paths,lock)
            drain(.45)
            assert again.pop is None and again.cfg["fps"]=="40" and not again.cfg["trainer"]
            again.destroy()
            drain()
            assert not errors, errors
            print("PASS · two launches, engine gate & persistence, one-time hint, trainer consent & disable, all five pages")


if __name__=="__main__":
    dest=Path(sys.argv[1]).resolve()
    dest.mkdir(parents=True,exist_ok=True)
    screen_suite(dest)
