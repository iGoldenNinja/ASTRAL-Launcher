"""Exercise GTK controls with disposable saves, simulated hardware and no networking."""
from pathlib import Path
import os
import sys
import tempfile
import time
import traceback
from unittest.mock import patch

sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from test_stories import configure, seed, MACHINE
from astral import window as ui, channel, hardware, saves, stories
from gi.repository import Gdk, Gtk, GLib


def descendants(widget):
    yield widget
    if isinstance(widget,Gtk.Container):
        for child in widget.get_children():
            yield from descendants(child)


def wait(predicate=lambda:True, pause=.06):
    limit=time.monotonic()+12
    ready=None
    while time.monotonic()<limit:
        while Gtk.events_pending():
            Gtk.main_iteration_do(False)
        if errors:
            raise errors[0]
        now=time.monotonic()
        if predicate():
            ready=ready or now
            if now-ready>=pause:
                return
        else:
            ready=None
        time.sleep(.005)
    raise AssertionError("GTK did not finish")


def picture(win, name):
    wait(pause=.22)
    w,h=win.get_size()
    print(name,w,h,flush=True)
    assert w<=1110
    if len(sys.argv)>1:
        output=Path(sys.argv[1])
        output.mkdir(exist_ok=True,parents=True)
        _,x,y=win.get_window().get_origin()
        Gdk.pixbuf_get_from_window(Gdk.get_default_root_window(),x,y,w,h).savev(str(output/(name+".png")),"png",[],[])


def labels(widget):
    return [item.get_text() for item in descendants(widget) if isinstance(item,Gtk.Label)]


def shown(win, name):
    widget=win.widgets[name]
    assert widget.get_sensitive()
    widget.grab_focus()
    widget.clicked()
    return widget


def choose(win,key,approve=None):
    wait(lambda:"start-"+key in win.widgets and not win.busy)
    child=win.widgets["start-"+key]
    if approve is not None:
        def dialog():
            for widget in Gtk.Window.list_toplevels():
                if isinstance(widget,Gtk.MessageDialog):
                    response=Gtk.ResponseType.OK if approve else Gtk.ResponseType.CANCEL
                    widget.response(response)
                    return False
            return True
        GLib.timeout_add(40,dialog)
    shown(win,"start-"+key)
    if approve is not False:
        assert win.busy
        assert "start-latest" not in win.widgets
    wait(lambda:not win.busy and "start-latest" in win.widgets)


assert os.geteuid()!=0 and os.getenv("DISPLAY") not in (None,"",":0")
errors=[]
def report(*args):
    errors.append(args[1])
    traceback.print_exception(*args)
sys.excepthook=report
GLib.set_prgname("ASTRAL")
GLib.set_application_name("ASTRAL")
ui.font()
with tempfile.TemporaryDirectory(prefix="Story UI ") as tmp, \
     patch.object(channel,"scan",side_effect=AssertionError("Unexpected network check")) as network, \
     patch.object(hardware,"probe",return_value=MACHINE):
    paths,cfg,book=configure(Path(tmp))
    with paths.exclusive() as fd:
        original=saves.inspect(book.main.root)
        initial=book.catalog(original)
        target=initial.main[1]
        win=ui.Window(paths,fd)
        wait(lambda:win.machine is not None)
        win.resize(910,534)
        wait(pause=.34)
        assert "next-save" not in win.widgets
        win.show_page("Saves")
        wait(lambda:"start-latest" in win.widgets)
        assert len([k for k in win.widgets if k.startswith("start-")])==5
        assert win.get_size().width<=920
        assert "Latest · Main saves" in labels(win.widgets["save_view"])
        picture(win,"saves-day")
        choose(win,"prologue",False)
        choose(win,target.key,False)
        assert not book.ids() and not book.preference.exists()
        choose(win,target.key,True)
        assert book.choice().selected==target.key and not book.ids()
        pinned="Pinned · Manual 04 · City Drive"
        assert pinned in labels(win.widgets["save_view"])
        assert "Each Play starts a new copy of this save." in labels(win.widgets["save_view"])
        assert "Next launch · "+pinned in labels(win.banner)
        picture(win,"pinned")
        win.show_page("Home")
        shown(win,"next-save")
        wait(lambda:"start-latest" in win.widgets)
        win.show_page("Home")
        win.choose_engine("pengvin")
        assert book.choice().selected==target.key
        pinned_home=labels(win.widgets["next-save"])[0]
        assert pinned_home.startswith(pinned) and "New copy each Play" in pinned_home
        assert "Each Play starts a new copy" in win.widgets["next-save"].get_tooltip_text()
        picture(win,"pinned-home")
        assert tuple(win.get_size())==(910,534)
        win.show_page("Saves")
        choose(win,"prologue",True)
        key=book.choice().selected
        assert len(book.ids())==1 and key.startswith("story-")
        assert not list(book.story(key)[1].root.iterdir())
        assert any(msg.startswith("New Prologue · ") for msg in labels(win.banner))
        assert "Started at the Prologue" in labels(win.widgets["save_view"])
        choose(win,"latest")
        assert book.choice()==stories.Choice()
        choose(win,key)
        assert book.choice().selected==key
        win.destroy()
        wait()
        vault=book.story(key)[1]
        seed(vault.root,15,"The Coast",pg=True,stamp=1798023320)
        vault.backup("Before PengVIn")
        seed(vault.root,15,"Late Return",version=2)
        ui.core.save(paths,cfg|dict(theme="night"))
        win=ui.Window(paths,fd)
        wait(lambda:win.machine is not None)
        shown(win,"next-save")
        wait(lambda:"start-"+key in win.widgets)
        win.resize(1110,655)
        wait(pause=.27)
        nested=book.catalog(original).stories[0].rows[0]
        assert nested.source==key
        win.scroll.get_vadjustment().set_value(390)
        picture(win,"story-night")
        choose(win,nested.key,True)
        assert book.choice().source==key
        (vault.root/saves.XUID/saves.SCID/saves.container_name("SARC0015")/"v2"/"1").write_bytes(b"edit")
        win.redraw()
        wait(lambda:"start-latest" in win.widgets)
        assert any(isinstance(w,Gtk.Label) and w.get_text()==stories.MISSING for w in descendants(win))
        choose(win,"latest")
        assert book.choice().selected=="latest"
        assert saves.inspect(book.main.root).key==original.key
        # A separate story keeps the original slot's name after the game
        # advances. Its launch controls must never describe that origin as a pin.
        choose(win,target.key,True)
        win.destroy()
        wait()
        story=book.prepare("VODKA").parent.name
        seed(book.story(story)[1].root,15,"River Bridge",pg=True,stamp=1798300000)
        win=ui.Window(paths,fd)
        wait(lambda:win.machine is not None)
        win.resize(910,534)
        wait(pause=.3)
        assert labels(win.widgets["next-save"])==[pinned_home]
        shown(win,"next-save")
        choose(win,story)
        assert book.choice().selected==story and book.choice().label==target.label
        assert book.catalog(original).stories[0].rows[0].name=="SARC0015"
        chosen="Continue · Latest in this story"
        view=labels(win.widgets["save_view"])
        assert chosen in view and "Started from "+target.label in view
        assert "River Bridge" in view and "✓  Continue latest" in view
        assert "Next launch · "+chosen in labels(win.banner)
        assert pinned not in view
        win.scroll.get_vadjustment().set_value(0)
        picture(win,"continue-night")
        assert tuple(win.get_size())==(910,534)
        win.show_page("Home")
        shortcut=win.widgets["next-save"]
        assert labels(shortcut)==[chosen] and "Manual 04" not in labels(shortcut)[0]
        assert "Started from "+target.label in shortcut.get_tooltip_text()
        assert "latest progress" in shortcut.get_accessible().get_name()
        picture(win,"continue-home")
        assert tuple(win.get_size())==(910,534)
        assert saves.inspect(book.main.root).key==original.key
        print("PASS identical origin label, Manual 04 pin vs continuation after SARC0015, Home, Saves and confirmation messages")
        assert not network.called
        win.destroy()
        wait()
print("PASS day, night, keyboard-focusable controls, real cancel and confirmation dialogs, busy lock, pin, unpin, restart, cross-engine choice, nested story, altered payload.")
