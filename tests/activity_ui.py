"""Real GTK controls in Xvfb using a disposable profile and no external client."""
from contextlib import ExitStack
from pathlib import Path
import os
import sys
import tempfile
import time
import traceback
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from astral import window as ui, channel, core, hardware, presence
from gi.repository import GLib, Gtk, Gdk

errors = []


def report(*args):
    errors.append(args[1])
    traceback.print_exception(*args)


def drain(delay=.15):
    until = time.monotonic()+delay
    while time.monotonic() < until:
        while Gtk.events_pending():
            Gtk.main_iteration_do(False)
        if errors:
            raise errors[0]
        time.sleep(.003)


def descendants(root):
    yield root
    if isinstance(root,Gtk.Container):
        for child in root.get_children():
            yield from descendants(child)


def activity(win):
    win.discord_button.clicked()
    drain(.28)
    assert win.pop and win.pop.get_visible()
    children = list(descendants(win.pop))
    assert "ASTRAL · Grand Theft Auto VI" in [w.get_text() for w in children if isinstance(w,Gtk.Label)]
    toggle, = [w for w in children if isinstance(w,Gtk.Switch)]
    assert toggle.get_sensitive()
    return toggle


def picture(win, name):
    if len(sys.argv) > 1:
        target = Path(sys.argv[1])
        target.mkdir(parents=True,exist_ok=True)
        drain(.2)
        screen = Gdk.get_default_root_window()
        _,x,y = win.get_window().get_origin()
        image = Gdk.pixbuf_get_from_window(screen,x,y,win.get_window().get_width(),win.get_window().get_height())
        image.savev(str(target/(name+".png")),"png",[],[])


assert os.geteuid() != 0 and os.getenv("DISPLAY") not in (None,"",":0")
sys.excepthook = report
GLib.set_prgname("ASTRAL")
GLib.set_application_name("ASTRAL")
ui.font()
amd = hardware.GPU("Radeon RX 9070 XT",0x1002,0x7550,"1.4",True)
fixture = hardware.Machine("GPU fixture",True,12,32,(amd,))

with tempfile.TemporaryDirectory(prefix="activity-") as tmp, ExitStack() as local:
    paths = core.Paths(*(Path(tmp)/p for p in ("cfg","data","cache","state"))).init()
    core.save(paths,core.DEFAULTS|dict(hint_seen=True,theme="day",engine="pengvin",auto_checks=False))
    fd = local.enter_context(paths.exclusive())
    scan = local.enter_context(patch.object(channel,"scan",side_effect=AssertionError("Unexpected check")))
    local.enter_context(patch.object(hardware,"probe",return_value=fixture))
    clients = local.enter_context(patch.object(presence,"_candidates",return_value=()))
    win = ui.Window(paths,fd)
    drain(.45)
    win.resize(910,534)
    drain(.4)
    print("Minimum layout", tuple(win.get_size()))
    assert win.get_size().width <= 920
    for element in (win.theme_toggle,win.discord_button,*win.nav.values()):
        assert element.get_mapped() and element.get_allocation().width>10
    toggle = activity(win)
    assert not toggle.get_active()
    picture(win,"day")
    toggle.set_active(True)
    drain()
    assert win.discord.status()=="ready"
    assert not clients.called
    win.pop.popdown()
    drain(.3)
    assert win.pop is None
    win.destroy()
    drain(.1)
    win = ui.Window(paths,fd)
    drain(.45)
    win.theme_toggle.clicked()
    drain(.3)
    assert win.night
    win.busy = True
    with win.discord.play(10):
        toggle = activity(win)
        assert toggle.get_active()
        assert clients.called
        assert win.discord.status()=="waiting"
        picture(win,"night")
        toggle.set_active(False)
        drain(.1)
        assert win.discord.status()=="off"
        win.pop.popdown()
        drain()
    win.busy = False
    for _ in range(5):
        assert not activity(win).get_active()
        win.pop.popdown()
        drain(.23)
    win.destroy()
    drain(.2)
    assert not scan.called and not errors
    assert not presence.Controller(paths).enabled
    print("PASS activity defaults, persistence, both themes, toggle during play, repeated open and close")
